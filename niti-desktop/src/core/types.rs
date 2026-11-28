//! The niti-core client contract, mirrored from the engine (src/server/events.ts,
//! src/events/bus.ts, src/orchestrator/*, src/usage.ts) the way the Go TUI mirrors it in
//! tui/internal/api/client.go and the Electron app in niti-app/.../lib/types.ts. Mirrored, not
//! generated: the app must build against an installed core, not a checkout. Every field a newer
//! core may add or an older one may lack is optional or defaulted, so neither breaks parsing.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentConfig {
    pub id: String,
    pub provider: String,
    pub model: String,
    pub role: String,
    pub system_prompt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lead: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<String>,
    #[serde(rename = "baseURL", skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_approve: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_output: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edit_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

impl AgentConfig {
    pub fn is_lead(&self) -> bool {
        self.lead.unwrap_or(false)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Pending,
    InProgress,
    Done,
    Failed,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Task {
    pub id: String,
    pub description: String,
    pub assigned_to: Option<String>,
    pub status: TaskStatus,
    pub attempts: Option<i64>,
    pub role: Option<String>,
    pub depends_on: Option<Vec<String>>,
    pub handoff_to: Option<Vec<String>>,
    pub acceptance: Option<String>,
    pub output: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub light_mode: bool,
    pub reduce_motion: bool,
    pub show_turn_duration: bool,
    pub open_agents_view: bool,
    pub project_instructions: bool,
    pub notify_on_done: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EngineSettings {
    pub auto_compact: bool,
    pub thinking_mode: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct LspInfo {
    pub name: String,
    pub command: String,
    pub extensions: Vec<String>,
    pub running: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct McpInfo {
    pub name: String,
    pub tools: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionInfo {
    pub agents: Vec<AgentConfig>,
    pub tasks: Vec<Task>,
    pub last_seq: i64,
    pub running: bool,
    pub root: String,
    pub lsp: Vec<LspInfo>,
    pub mcp: Vec<McpInfo>,
    pub context_limits: HashMap<String, i64>,
    pub settings: EngineSettings,
    pub prefs: Prefs,
    pub auto: bool,
    pub theme: Option<String>,
    pub awake: Option<AwakeState>,
    pub goal: Option<GoalStatus>,
    pub remote: Option<RemoteState>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Phone {
    pub id: String,
    pub name: String,
    pub online: bool,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoteState {
    pub signed_in: bool,
    pub email: Option<String>,
    pub relay: Option<String>,
    pub enabled: bool,
    /// "up" | "connecting" | "off"
    pub link: String,
    pub phones: Vec<Phone>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AwakeState {
    #[default]
    Off,
    Lid,
    Open,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct GoalUsed {
    pub tokens: f64,
    pub cost: f64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct GoalBudget {
    pub tokens: Option<f64>,
    pub usd: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct GoalVerdict {
    pub round: i64,
    pub done: bool,
    pub reason: String,
    pub next: String,
    pub changed: bool,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GoalStatus {
    pub objective: String,
    /// running | paused | done | blocked | budget | rounds | stopped
    pub state: String,
    pub reason: String,
    pub round: i64,
    pub max_rounds: i64,
    pub used: GoalUsed,
    pub budget: GoalBudget,
    pub verdicts: Vec<GoalVerdict>,
    pub notes: Vec<String>,
    pub error: bool,
}

impl GoalStatus {
    /// Running, or paused waiting to be resumed: the goal still holds the session.
    pub fn live(&self) -> bool {
        self.state == "running" || self.state == "paused"
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct HunkLine {
    /// "+", "-" or " "
    pub k: String,
    pub t: String,
    pub o: Option<i64>,
    pub n: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Hunk {
    pub lines: Vec<HunkLine>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Todo {
    pub text: String,
    /// pending | doing | done
    pub status: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct AcceptCheck {
    pub name: String,
    pub ok: bool,
    pub detail: Option<String>,
    /// "must" | "quality"
    pub grade: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentEvent {
    pub agent_id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub payload: String,
    pub time: i64,
    pub path: Option<String>,
    pub diff: Option<String>,
    pub call_id: Option<String>,
    pub phase: Option<String>,
    pub tool: Option<String>,
    pub ok: Option<bool>,
    pub duration_ms: Option<i64>,
    pub exit_code: Option<i64>,
    pub outcome: Option<String>,
    pub lines: Option<i64>,
    pub head: Option<Vec<String>>,
    pub tail: Option<Vec<String>>,
    pub body: Option<Vec<String>>,
    pub hunks: Option<Vec<Hunk>>,
    pub added: Option<i64>,
    pub removed: Option<i64>,
    pub more: Option<i64>,
    pub todos: Option<Vec<Todo>>,
    pub protocol: Option<String>,
    pub checks: Option<Vec<AcceptCheck>>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct AgentMessage {
    pub id: String,
    pub from: String,
    pub to: String,
    /// handoff | question | answer | artifact | review | broadcast | note
    pub kind: String,
    pub subject: String,
    pub body: String,
    pub refs: Option<Vec<String>>,
    pub time: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlannedTask {
    pub id: String,
    pub description: String,
    pub role: String,
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OrchestrationEvent {
    Plan {
        #[serde(default)]
        goal: String,
        #[serde(default)]
        tasks: Vec<PlannedTask>,
        #[serde(default)]
        time: i64,
    },
    TaskReady {
        #[serde(rename = "taskId")]
        task_id: String,
        role: String,
    },
    TaskStarted {
        #[serde(rename = "taskId")]
        task_id: String,
        role: String,
    },
    TaskDone {
        #[serde(rename = "taskId")]
        task_id: String,
        role: String,
        ok: bool,
        completed: i64,
        total: i64,
    },
    Handoff {
        #[serde(rename = "taskId")]
        task_id: String,
        from: String,
        to: Vec<String>,
        time: i64,
    },
    Replan {
        #[serde(rename = "taskId")]
        task_id: String,
        role: String,
        action: String,
        reason: Option<String>,
        time: i64,
    },
    Review {
        #[serde(rename = "taskId")]
        task_id: String,
        reviewer: String,
        phase: String,
        time: i64,
    },
    Reassign {
        #[serde(rename = "taskId")]
        task_id: String,
        role: String,
        time: i64,
    },
    Integrate {
        summary: String,
        next: Option<Vec<String>>,
        time: i64,
    },
    Complete {
        completed: i64,
        total: i64,
        cancelled: Option<bool>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentUsage {
    pub input_tokens: f64,
    pub output_tokens: f64,
    pub calls: f64,
    pub last_input: f64,
    pub cache_read_tokens: f64,
    pub cache_write_tokens: f64,
    pub reasoning_tokens: f64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RateLimitSnapshot {
    pub provider: String,
    pub remaining_tokens: Option<f64>,
    pub remaining_requests: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Totals {
    pub input_tokens: f64,
    pub output_tokens: f64,
    pub calls: f64,
    pub cache_read_tokens: f64,
    pub cache_write_tokens: f64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ApprovalRequest {
    pub id: Option<i64>,
    pub agent_id: String,
    pub tool: String,
    pub input: serde_json::Map<String, serde_json::Value>,
    pub dangerous: Option<bool>,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct FileChange {
    pub path: String,
    pub added: i64,
    pub removed: i64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TurnSummary {
    pub goal: String,
    pub ok: bool,
    pub cancelled: bool,
    pub summary: String,
    pub next: Vec<String>,
    pub files: Vec<FileChange>,
    pub duration_ms: i64,
    pub tokens: f64,
    pub cost: f64,
    pub cost_known: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct AgentUsageRow {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    pub usage: AgentUsage,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct LockHolder {
    pub path: String,
    pub holder: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DownloadProgress {
    pub id: String,
    pub repo: String,
    pub quant: String,
    /// queued | downloading | verifying | done | error | cancelled
    pub state: String,
    pub received: f64,
    pub total: f64,
    pub bytes_per_sec: f64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct RuntimeStatus {
    pub model: String,
    /// installing | waiting | loading | checking | ready | stopped | error
    pub state: String,
    pub waiting_for: Option<Vec<String>>,
    pub reason: Option<String>,
    pub engine: Option<String>,
    pub stage: Option<String>,
    pub received: Option<f64>,
    pub total: Option<f64>,
    pub ctx: Option<i64>,
    pub slots: Option<i64>,
    pub error: Option<String>,
}

/// The body of one event on `/events`. `seq` and `time` sit beside `kind` on the wire and are read
/// separately (`Envelope`), so every variant here is only its own fields.
// Events live for one batch on their way into the reducer: boxing the big ones buys nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventBody {
    AgentEvent {
        event: AgentEvent,
    },
    AgentMessage {
        message: AgentMessage,
    },
    Orchestration {
        event: OrchestrationEvent,
    },
    Usage {
        #[serde(default)]
        agents: Vec<AgentUsageRow>,
        #[serde(default)]
        totals: Totals,
        #[serde(default, rename = "rateLimits")]
        rate_limits: Vec<RateLimitSnapshot>,
        #[serde(default)]
        cost: f64,
        #[serde(default = "yes", rename = "costKnown")]
        cost_known: bool,
    },
    ApprovalRequest {
        #[serde(default)]
        requests: Vec<ApprovalRequest>,
    },
    Lock {
        #[serde(default)]
        holders: Vec<LockHolder>,
    },
    Session {
        state: String,
        goal: Option<String>,
    },
    Theme {
        #[serde(default)]
        theme: String,
    },
    Awake {
        state: AwakeState,
    },
    Goal {
        status: Option<GoalStatus>,
    },
    Remote {
        remote: RemoteState,
    },
    SessionReset,
    TurnSummary(TurnSummary),
    LocalDownload {
        download: DownloadProgress,
    },
    LocalRuntime {
        runtime: RuntimeStatus,
    },
    Resync {
        #[serde(default)]
        missed: i64,
    },
    /// Synthesized by the client's SSE layer: the core never sends this.
    Connection {
        state: String,
    },
    #[serde(other)]
    Unknown,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Envelope {
    seq: Option<i64>,
    time: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct ServerEvent {
    pub seq: Option<i64>,
    pub time: i64,
    pub body: EventBody,
}

impl ServerEvent {
    pub fn parse(data: &str) -> Option<ServerEvent> {
        let v: serde_json::Value = serde_json::from_str(data).ok()?;
        let env: Envelope = serde_json::from_value(v.clone()).unwrap_or_default();
        let body: EventBody = serde_json::from_value(v).ok()?;
        Some(ServerEvent { seq: env.seq, time: env.time.unwrap_or_else(now_ms), body })
    }

    pub fn connection(state: &str, seq: i64) -> ServerEvent {
        ServerEvent { seq: Some(seq), time: now_ms(), body: EventBody::Connection { state: state.into() } }
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CommandInfo {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CommandResult {
    pub ok: bool,
    pub message: String,
    pub view: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct DayStat {
    pub date: String,
    pub tokens: f64,
    pub msgs: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelStat {
    pub name: String,
    pub in_tokens: f64,
    pub out_tokens: f64,
    pub msgs: f64,
    pub usd: f64,
    pub priced: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Stats {
    pub per_day: Vec<DayStat>,
    pub per_model: Vec<ModelStat>,
    pub sessions: f64,
    pub in_tokens: f64,
    pub out_tokens: f64,
    pub longest_session_ms: f64,
    pub total_usd: f64,
    pub cost_complete: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct GraphNode {
    pub id: String,
    pub label: String,
    pub group: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct GraphEdge {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct FileGraph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ProviderRow {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Providers {
    pub byok: Vec<ProviderRow>,
    pub local: Vec<ProviderRow>,
    pub login: Vec<ProviderRow>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Credential {
    pub provider: String,
    /// api | oauth | local
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Checkpoint {
    pub id: i64,
    pub path: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionRow {
    pub id: String,
    pub agent_id: String,
    pub task_id: Option<String>,
    pub kind: String,
    pub provider: String,
    pub model: String,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorktreeStatus {
    pub active: Option<bool>,
    pub path: Option<String>,
    pub branch: Option<String>,
    pub diff_stat: Option<String>,
}

impl WorktreeStatus {
    pub fn is_active(&self) -> bool {
        self.active != Some(false) && self.path.is_some()
    }
}

// --- local models (src/local/*) ------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Fit {
    /// runs-well | tight | wont-fit
    pub tier: String,
    pub need: f64,
    pub budget: f64,
    pub ctx: f64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct QuantFile {
    pub quant: String,
    pub files: Vec<String>,
    pub bpw: f64,
    pub size: Option<f64>,
    pub estimated: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Pick {
    pub quant: String,
    pub fit: Fit,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CatalogModel {
    pub repo: String,
    pub format: String,
    pub name: String,
    pub author: String,
    pub downloads: f64,
    pub likes: f64,
    pub last_modified: Option<String>,
    pub license: Option<String>,
    pub gated: bool,
    pub params: Option<f64>,
    pub architecture: Option<String>,
    pub context_length: Option<f64>,
    pub tools: bool,
    pub thinking: bool,
    pub quants: Vec<QuantFile>,
    pub pick: Option<Pick>,
    pub installed: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ModelDetail {
    #[serde(flatten)]
    pub model: CatalogModel,
    pub readme: String,
    pub fits: HashMap<String, Fit>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CatalogResult {
    pub models: Vec<CatalogModel>,
    pub offline: Option<bool>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelProbe {
    pub version: i64,
    pub checked_at: i64,
    pub engine: String,
    pub tool_mode: String,
    pub plan_mode: String,
    pub thinking: String,
    pub tokens_per_sec: Option<f64>,
    /// ready | partial | chat-only
    pub verdict: String,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct InstalledModel {
    pub id: String,
    pub repo: String,
    pub quant: String,
    pub format: Option<String>,
    pub path: Option<String>,
    pub source: Option<String>,
    pub files: Vec<String>,
    pub bytes: f64,
    pub params: Option<f64>,
    pub architecture: Option<String>,
    pub context_length: Option<f64>,
    pub tools: Option<bool>,
    pub thinking: Option<bool>,
    pub license: Option<String>,
    pub installed_at: i64,
    pub last_used: Option<i64>,
    pub tool_format: Option<String>,
    pub probe: Option<ModelProbe>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeviceInfo {
    pub total_memory: f64,
    pub gpu_budget: f64,
    pub apple_silicon: bool,
    pub chip: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct MlxInfo {
    pub supported: bool,
    pub installed: bool,
    pub installing: bool,
    pub bytes: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LocalDevice {
    pub device: DeviceInfo,
    pub models_dir: String,
    pub disk_usage: f64,
    pub runtime_available: bool,
    pub mlx: MlxInfo,
    pub runtime: Vec<RuntimeStatus>,
}

/// What the Models page asks the catalogue for (GET /local/catalog).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct CatalogQuery {
    /// "recommended" | "all"
    pub tab: String,
    pub q: String,
    /// downloads | likes | trendingScore | lastModified
    pub sort: String,
    pub tools: bool,
    pub fits: bool,
    /// small | medium | large
    pub size: String,
    /// any | gguf | mlx
    pub format: String,
}

/// Whether a team's local models fit in memory together (POST /local/team-fit).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TeamFit {
    pub together: bool,
    pub need: f64,
    pub budget: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FoundModel {
    pub id: String,
    pub repo: String,
    pub quant: String,
    pub format: String,
    pub path: String,
    pub bytes: f64,
    pub source: String,
    pub params: Option<f64>,
    pub context_length: Option<f64>,
    pub added: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_agent_event_with_seq() {
        let e = ServerEvent::parse(
            r#"{"kind":"agent_event","seq":7,"time":5,"event":{"agentId":"a","type":"delta","payload":"hi","time":5}}"#,
        )
        .unwrap();
        assert_eq!(e.seq, Some(7));
        match e.body {
            EventBody::AgentEvent { event } => assert_eq!(event.payload, "hi"),
            _ => panic!("wrong kind"),
        }
    }

    #[test]
    fn parses_turn_summary_flattened() {
        let e = ServerEvent::parse(
            r#"{"kind":"turn_summary","seq":1,"time":1,"goal":"g","ok":true,"cancelled":false,"summary":"s","next":[],"files":[],"durationMs":3,"tokens":4,"cost":0.1,"costKnown":true}"#,
        )
        .unwrap();
        assert!(matches!(e.body, EventBody::TurnSummary(ref t) if t.goal == "g" && t.duration_ms == 3));
    }

    #[test]
    fn unknown_kinds_do_not_fail() {
        let e = ServerEvent::parse(r#"{"kind":"something_new","seq":2,"time":1}"#).unwrap();
        assert!(matches!(e.body, EventBody::Unknown));
    }

    #[test]
    fn unknown_orchestration_does_not_fail() {
        let e = ServerEvent::parse(r#"{"kind":"orchestration","seq":3,"time":1,"event":{"type":"brand_new","x":1}}"#).unwrap();
        assert!(matches!(e.body, EventBody::Orchestration { event: OrchestrationEvent::Unknown }));
    }
}
