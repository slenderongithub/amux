//! The session as the app shows it: niti-core's event stream folded into per-agent transcripts,
//! the task board, usage, approvals and the activity feed. A port of niti-app/.../lib/reducer.ts
//! (itself the TUI's tui/internal/session/session.go reducer) that keeps *structure*, not styled
//! lines: a tool call stays a tool call and a diff stays hunks, so the UI can draw and animate each
//! kind. Unlike the React port it mutates in place: GPUI re-renders the entity that owns it.

use std::collections::{BTreeSet, HashMap};

use super::humanize::{NoteTone, describe_call, note_for, parse_call, truncate};
use crate::core::types::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    Running,
    Ok,
    Fail,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ItemKind {
    Text { text: String, streaming: bool },
    Tool {
        call_id: Option<String>,
        tool: String,
        verb: String,
        target: String,
        status: ToolStatus,
        started_at: i64,
        duration_ms: Option<i64>,
        live: Option<Vec<String>>,
        outcome: Option<String>,
        error: Option<String>,
    },
    Shell {
        call_id: Option<String>,
        command: String,
        ok: bool,
        duration_ms: i64,
        outcome: Option<String>,
        body: Vec<String>,
        lines: i64,
        exit_code: Option<i64>,
    },
    Diff {
        call_id: Option<String>,
        path: String,
        created: bool,
        added: i64,
        removed: i64,
        hunks: Vec<Hunk>,
        more: i64,
        duration_ms: Option<i64>,
    },
    Note { tone: NoteTone, text: String, key_error: bool },
    PlanDone { steps: usize },
    Checks { checks: Vec<AcceptCheck> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: u64,
    pub time: i64,
    pub kind: ItemKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    Idle,
    Working,
    Done,
    Failed,
}

#[derive(Debug, Clone)]
pub struct AgentView {
    pub id: String,
    pub index: usize,
    pub cfg: AgentConfig,
    pub status: AgentStatus,
    pub activity: String,
    pub usage: AgentUsage,
    pub ctx_limit: f64,
    pub items: Vec<Item>,
    pub todos: Option<Vec<Todo>>,
    pub last_active: i64,
    /// Bumps on every change, so a view can tell its agent moved without diffing items.
    pub rev: u64,
}

impl AgentView {
    pub fn ctx_pct(&self) -> f64 {
        if self.ctx_limit <= 0.0 { 0.0 } else { (self.usage.last_input * 100.0 / self.ctx_limit).min(100.0) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedTone {
    Handoff,
    Review,
    Replan,
    Integrate,
    Info,
}

#[derive(Debug, Clone)]
pub enum FeedKind {
    Message(AgentMessage),
    Event { text: String, tone: FeedTone },
}

#[derive(Debug, Clone)]
pub struct FeedItem {
    pub id: u64,
    pub time: i64,
    pub kind: FeedKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touch {
    Read,
    Modified,
    Added,
}

#[derive(Debug, Clone)]
pub struct Run {
    pub summary: TurnSummary,
    pub at: i64,
}

#[derive(Debug, Clone)]
pub struct SessionState {
    pub ready: bool,
    pub root: String,
    pub agents: HashMap<String, AgentView>,
    pub order: Vec<String>,
    pub lead_id: Option<String>,
    pub tasks: Vec<Task>,
    pub goal: String,
    pub active: bool,
    pub awake: AwakeState,
    pub goal_status: Option<GoalStatus>,
    pub remote: Option<RemoteState>,
    pub downloads: HashMap<String, DownloadProgress>,
    pub runtime: HashMap<String, RuntimeStatus>,
    pub progress: f64,
    pub status: String,
    pub planned_goal: String,
    pub messages: Vec<AgentMessage>,
    pub feed: Vec<FeedItem>,
    pub approvals: Vec<ApprovalRequest>,
    pub totals: Totals,
    pub cost: f64,
    pub cost_known: bool,
    pub rate_limits: Vec<RateLimitSnapshot>,
    pub summary: Option<TurnSummary>,
    pub runs: Vec<Run>,
    pub touched: HashMap<String, Touch>,
    pub locks: HashMap<String, String>,
    pub changed_lines: HashMap<String, Vec<i64>>,
    pub online: bool,
    pub missed: i64,
    pub file_epoch: u64,
    pub system: Vec<Item>,
    pub last_seq: i64,
    pub next_id: u64,
    pub run_started_at: i64,
    pub auto: bool,
    pub prefs: Prefs,
    pub settings: EngineSettings,
    pub lsp: Vec<LspInfo>,
    pub mcp: Vec<McpInfo>,
}

const ITEM_MAX: usize = 800;
const FEED_MAX: usize = 300;
const DEFAULT_CTX: f64 = 128_000.0;

impl Default for SessionState {
    fn default() -> Self {
        SessionState {
            ready: false,
            root: String::new(),
            agents: HashMap::new(),
            order: Vec::new(),
            lead_id: None,
            tasks: Vec::new(),
            goal: String::new(),
            active: false,
            awake: AwakeState::Off,
            goal_status: None,
            remote: None,
            downloads: HashMap::new(),
            runtime: HashMap::new(),
            progress: 0.0,
            status: String::new(),
            planned_goal: String::new(),
            messages: Vec::new(),
            feed: Vec::new(),
            approvals: Vec::new(),
            totals: Totals::default(),
            cost: 0.0,
            cost_known: true,
            rate_limits: Vec::new(),
            summary: None,
            runs: Vec::new(),
            touched: HashMap::new(),
            locks: HashMap::new(),
            changed_lines: HashMap::new(),
            online: true,
            missed: 0,
            file_epoch: 0,
            system: Vec::new(),
            last_seq: 0,
            next_id: 1,
            run_started_at: 0,
            auto: false,
            prefs: Prefs::default(),
            settings: EngineSettings::default(),
            lsp: Vec::new(),
            mcp: Vec::new(),
        }
    }
}

fn cap_items(items: &mut Vec<Item>) {
    if items.len() > ITEM_MAX {
        let drop = items.len() - ITEM_MAX;
        items.drain(..drop);
    }
}

fn find_tool(a: &AgentView, call_id: Option<&str>) -> Option<usize> {
    a.items.iter().rposition(|it| match &it.kind {
        ItemKind::Tool { call_id: cid, status, .. } => match call_id {
            Some(c) => cid.as_deref() == Some(c),
            None => *status == ToolStatus::Running,
        },
        _ => false,
    })
}

fn close_streaming(a: &mut AgentView) {
    if let Some(Item { kind: ItemKind::Text { streaming, .. }, .. }) = a.items.last_mut() {
        *streaming = false;
    }
}

/// Running tools the agent has moved past are done: nothing may spin forever.
fn settle_running(a: &mut AgentView, time: i64, except: Option<&str>) {
    let start = a.items.len().saturating_sub(20);
    for it in a.items[start..].iter_mut() {
        if let ItemKind::Tool { status, call_id, duration_ms, started_at, live, .. } = &mut it.kind {
            if *status == ToolStatus::Running && (except.is_none() || call_id.as_deref() != except) {
                *status = ToolStatus::Ok;
                if duration_ms.is_none() {
                    *duration_ms = Some((time - *started_at).max(0));
                }
                *live = None;
            }
        }
    }
}

fn is_create(ae: &AgentEvent) -> bool {
    let first = ae.hunks.as_ref().and_then(|h| h.first()).and_then(|h| h.lines.first());
    ae.removed.unwrap_or(0) == 0 && first.is_some_and(|f| f.k == "+" && f.o.unwrap_or(0) == 0)
}

impl SessionState {
    pub fn from_session(info: SessionInfo, prev: Option<&SessionState>) -> SessionState {
        let mut s = match prev {
            // A re-fetch of /session (model switch, settings) keeps everything the stream built.
            Some(p) => p.clone(),
            None => SessionState::default(),
        };
        s.ready = true;
        s.root = info.root.clone();
        s.last_seq = s.last_seq.max(info.last_seq);
        s.active = info.running;
        s.awake = info.awake.unwrap_or_default();
        s.goal_status = info.goal.clone();
        s.remote = info.remote.clone();
        s.tasks = info.tasks.clone();
        s.auto = info.auto;
        s.prefs = info.prefs.clone();
        s.settings = info.settings.clone();
        s.lsp = info.lsp.clone();
        s.mcp = info.mcp.clone();
        let mut agents = HashMap::new();
        s.order.clear();
        for (i, cfg) in info.agents.iter().enumerate() {
            let old = prev.and_then(|p| p.agents.get(&cfg.id));
            agents.insert(
                cfg.id.clone(),
                AgentView {
                    id: cfg.id.clone(),
                    index: i,
                    cfg: cfg.clone(),
                    status: old.map(|o| o.status).unwrap_or(AgentStatus::Idle),
                    activity: old.map(|o| o.activity.clone()).unwrap_or_default(),
                    usage: old.map(|o| o.usage.clone()).unwrap_or_default(),
                    ctx_limit: info.context_limits.get(&cfg.id).map(|v| *v as f64).filter(|v| *v > 0.0).unwrap_or(DEFAULT_CTX),
                    items: old.map(|o| o.items.clone()).unwrap_or_default(),
                    todos: old.and_then(|o| o.todos.clone()),
                    last_active: old.map(|o| o.last_active).unwrap_or(0),
                    rev: old.map(|o| o.rev + 1).unwrap_or(0),
                },
            );
            s.order.push(cfg.id.clone());
        }
        s.agents = agents;
        s.lead_id = info.agents.iter().find(|a| a.is_lead()).or(info.agents.first()).map(|a| a.id.clone());
        s
    }

    fn id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn push_feed(&mut self, kind: FeedKind, time: i64) {
        let id = self.id();
        self.feed.push(FeedItem { id, time, kind });
        if self.feed.len() > FEED_MAX {
            let drop = self.feed.len() - FEED_MAX;
            self.feed.drain(..drop);
        }
    }

    fn mark_touched(&mut self, path: &str, kind: Touch) {
        let p = path.strip_prefix("./").unwrap_or(path).to_string();
        match self.touched.get(&p) {
            Some(Touch::Added) => {}
            Some(Touch::Modified) if kind == Touch::Read => {}
            _ => {
                self.touched.insert(p, kind);
            }
        }
    }

    fn note_changed_lines(&mut self, ae: &AgentEvent) {
        let (Some(path), Some(hunks)) = (&ae.path, &ae.hunks) else { return };
        let mut set: BTreeSet<i64> = self.changed_lines.get(path).map(|v| v.iter().copied().collect()).unwrap_or_default();
        for h in hunks {
            for l in &h.lines {
                if l.k == "+" {
                    if let Some(n) = l.n.filter(|n| *n > 0) {
                        set.insert(n);
                    }
                }
            }
        }
        self.changed_lines.insert(path.clone(), set.into_iter().collect());
    }

    pub fn apply_events(&mut self, events: Vec<ServerEvent>) {
        for e in events {
            self.apply_event(e);
        }
    }

    pub fn apply_event(&mut self, e: ServerEvent) {
        if let Some(seq) = e.seq {
            if !matches!(e.body, EventBody::Connection { .. } | EventBody::Resync { .. }) {
                self.last_seq = self.last_seq.max(seq);
            }
        }
        let time = e.time;
        match e.body {
            EventBody::AgentEvent { event } => self.apply_agent_event(event),
            EventBody::Orchestration { event } => self.apply_orch(event, time),
            EventBody::AgentMessage { message } => {
                self.messages.push(message.clone());
                if self.messages.len() > FEED_MAX {
                    let drop = self.messages.len() - FEED_MAX;
                    self.messages.drain(..drop);
                }
                let t = message.time;
                self.push_feed(FeedKind::Message(message), t);
            }
            EventBody::Usage { agents, totals, rate_limits, cost, cost_known } => {
                self.totals = totals;
                self.cost = cost;
                self.cost_known = cost_known;
                self.rate_limits = rate_limits;
                for u in agents {
                    if let Some(a) = self.agents.get_mut(&u.agent_id) {
                        a.usage = u.usage;
                        a.rev += 1;
                    }
                }
            }
            EventBody::ApprovalRequest { requests } => self.approvals = requests,
            EventBody::Session { state, goal } => self.apply_session(&state, goal, time),
            EventBody::TurnSummary(summary) => {
                self.summary = Some(summary.clone());
                self.runs.push(Run { summary, at: time });
                if self.runs.len() > 100 {
                    self.runs.remove(0);
                }
            }
            EventBody::SessionReset => self.reset(),
            EventBody::Resync { missed } => {
                self.missed = missed;
                self.status = format!("reconnected, but {missed} events were lost while away — output may be incomplete");
            }
            EventBody::Connection { state } => {
                self.online = state != "lost";
                self.status = if self.online { "reconnected".into() } else { "lost the core — reconnecting…".into() };
            }
            EventBody::Lock { holders } => {
                let pre = if self.root.ends_with('/') { self.root.clone() } else { format!("{}/", self.root) };
                self.locks = holders
                    .into_iter()
                    .filter_map(|h| h.path.strip_prefix(&pre).map(|p| (p.to_string(), h.holder.clone())))
                    .collect();
            }
            EventBody::Awake { state } => self.awake = state,
            EventBody::Goal { status } => self.goal_status = status,
            EventBody::Remote { remote } => self.remote = Some(remote),
            EventBody::LocalDownload { download } => {
                self.downloads.insert(download.id.clone(), download);
            }
            EventBody::LocalRuntime { runtime } => {
                self.runtime.insert(runtime.model.clone(), runtime);
            }
            EventBody::Theme { .. } | EventBody::Unknown => {}
        }
    }

    fn apply_session(&mut self, state: &str, goal: Option<String>, time: i64) {
        self.active = state == "started";
        match state {
            "started" => {
                if let Some(g) = goal {
                    self.goal = g;
                }
                self.progress = 0.0;
                self.status = "running".into();
                self.summary = None;
                self.run_started_at = time;
            }
            "ended" => {
                self.progress = 100.0;
                if !(self.status.starts_with("finished with") || self.status.starts_with("cancelled")) {
                    self.status = "done".into();
                }
                if let Some(g) = &self.goal_status {
                    if g.state == "running" {
                        self.status = format!("goal round {} done — starting the next", g.round);
                    }
                }
                for id in self.order.clone() {
                    if let Some(a) = self.agents.get_mut(&id) {
                        if a.status == AgentStatus::Working {
                            a.status = AgentStatus::Idle;
                        }
                        close_streaming(a);
                        settle_running(a, time, None);
                        a.rev += 1;
                    }
                }
            }
            "cancelled" => self.status = "cancelled".into(),
            _ => {}
        }
    }

    fn reset(&mut self) {
        let keep = std::mem::take(self);
        let mut agents = keep.agents;
        for a in agents.values_mut() {
            a.status = AgentStatus::Idle;
            a.activity.clear();
            a.usage = AgentUsage::default();
            a.items.clear();
            a.todos = None;
            a.rev += 1;
        }
        // /clear wipes the transcript, not the Mac's sleep state, the goal or the link.
        *self = SessionState {
            ready: true,
            root: keep.root,
            agents,
            order: keep.order,
            lead_id: keep.lead_id,
            last_seq: keep.last_seq,
            next_id: keep.next_id,
            file_epoch: keep.file_epoch + 1,
            awake: keep.awake,
            goal_status: keep.goal_status,
            remote: keep.remote,
            downloads: keep.downloads,
            runtime: keep.runtime,
            auto: keep.auto,
            prefs: keep.prefs,
            settings: keep.settings,
            lsp: keep.lsp,
            mcp: keep.mcp,
            status: "session cleared".into(),
            ..SessionState::default()
        };
    }

    fn set_task(&mut self, id: &str, status: Option<TaskStatus>, assigned: Option<&str>) {
        for t in self.tasks.iter_mut().filter(|t| t.id == id) {
            if let Some(s) = status {
                t.status = s;
            }
            if let Some(a) = assigned {
                t.assigned_to = Some(a.to_string());
            }
        }
    }

    fn apply_orch(&mut self, oe: OrchestrationEvent, time: i64) {
        use OrchestrationEvent as O;
        match oe {
            O::Plan { goal, tasks, .. } => {
                self.tasks = tasks
                    .into_iter()
                    .map(|t| Task {
                        id: t.id,
                        description: t.description,
                        assigned_to: Some(t.role.clone()),
                        role: Some(t.role),
                        status: TaskStatus::Pending,
                        depends_on: Some(t.depends_on),
                        ..Task::default()
                    })
                    .collect();
                if !goal.is_empty() {
                    self.goal = goal;
                }
            }
            O::TaskStarted { task_id, role } => {
                self.set_task(&task_id, Some(TaskStatus::InProgress), Some(&role));
                if let Some(a) = self.agents.get_mut(&role) {
                    a.status = AgentStatus::Working;
                    a.rev += 1;
                }
            }
            O::TaskDone { task_id, role, ok, completed, total } => {
                self.set_task(&task_id, Some(if ok { TaskStatus::Done } else { TaskStatus::Failed }), None);
                if let Some(a) = self.agents.get_mut(&role) {
                    a.status = AgentStatus::Idle;
                    a.rev += 1;
                }
                if total > 0 {
                    self.progress = (completed as f64 * 100.0 / total as f64).round();
                }
            }
            O::Reassign { task_id, role, time } => {
                for t in self.tasks.iter_mut().filter(|t| t.id == task_id) {
                    t.assigned_to = Some(role.clone());
                    t.role = Some(role.clone());
                }
                self.push_feed(FeedKind::Event { tone: FeedTone::Info, text: format!("{task_id} reassigned to {role}") }, time);
            }
            O::Handoff { task_id, from, to, time } => {
                let text = format!("{from} hands off {task_id} → {}", to.join(", "));
                self.push_feed(FeedKind::Event { tone: FeedTone::Handoff, text }, time);
            }
            O::Review { task_id, reviewer, phase, time } => {
                let text = match phase.as_str() {
                    "requested" => format!("{reviewer} reviews {task_id}"),
                    "approved" => format!("{reviewer} approved {task_id}"),
                    _ => format!("{reviewer} requested changes on {task_id}"),
                };
                self.push_feed(FeedKind::Event { tone: FeedTone::Review, text }, time);
            }
            O::Replan { task_id, action, reason, time, .. } => {
                let why = reason.map(|r| format!(" — {}", truncate(&r, 80))).unwrap_or_default();
                self.push_feed(FeedKind::Event { tone: FeedTone::Replan, text: format!("orchestrator replans {task_id}: {action}{why}") }, time);
            }
            O::Integrate { summary, time, .. } => {
                self.push_feed(FeedKind::Event { tone: FeedTone::Integrate, text: format!("orchestrator: {}", truncate(&summary, 120)) }, time);
            }
            O::Complete { completed, total, cancelled } => {
                self.progress = if total > 0 { (completed as f64 * 100.0 / total as f64).round() } else { 100.0 };
                if cancelled.unwrap_or(false) {
                    self.status = format!("cancelled — {completed}/{total} tasks done");
                } else if completed < total {
                    self.status = format!("finished with {completed} of {total} tasks done");
                }
            }
            O::TaskReady { .. } | O::Unknown => {}
        }
        let _ = time;
    }

    fn apply_agent_event(&mut self, ae: AgentEvent) {
        if ae.kind == "external_change" {
            self.file_epoch += 1;
            return;
        }
        if ae.agent_id == "orchestrator" || ae.agent_id == "system" || !self.agents.contains_key(&ae.agent_id) {
            if ae.kind == "error" || ae.kind == "warning" {
                if let Some(n) = note_for(&ae.kind, &ae.payload) {
                    let id = self.id();
                    self.system.push(Item { id, time: ae.time, kind: ItemKind::Note { tone: n.tone, text: n.text, key_error: n.key_error } });
                    if self.system.len() > 50 {
                        self.system.remove(0);
                    }
                }
            }
            return;
        }
        // Ids are handed out before borrowing the agent.
        let fresh = self.next_id;
        self.next_id += 2;
        let mut touched: Vec<(String, Touch)> = Vec::new();
        let mut bump_epoch = false;
        let mut changed = false;
        {
            let a = self.agents.get_mut(&ae.agent_id).expect("checked above");
            a.rev += 1;
            a.last_active = ae.time;
            apply_to_agent(a, &ae, fresh, &mut touched, &mut bump_epoch, &mut changed);
        }
        for (p, k) in touched {
            self.mark_touched(&p, k);
        }
        if changed {
            self.note_changed_lines(&ae);
        }
        if bump_epoch {
            self.file_epoch += 1;
        }
    }

    // --- derived helpers the UI shares ------------------------------------------------------

    /// Where a message typed mid-run goes when the user hasn't picked one: the focused agent if
    /// it's working, else the first working one, else the lead (the TUI's steerTarget rule).
    pub fn steer_target(&self, focused: Option<&str>) -> Option<String> {
        if let Some(f) = focused {
            if self.agents.get(f).is_some_and(|a| a.status == AgentStatus::Working) {
                return Some(f.to_string());
            }
        }
        self.order
            .iter()
            .find(|id| self.agents.get(*id).is_some_and(|a| a.status == AgentStatus::Working))
            .cloned()
            .or_else(|| self.lead_id.clone())
            .or_else(|| self.order.first().cloned())
    }

    pub fn working(&self) -> Vec<String> {
        self.order.iter().filter(|id| self.agents.get(*id).is_some_and(|a| a.status == AgentStatus::Working)).cloned().collect()
    }

    pub fn agent(&self, id: &str) -> Option<&AgentView> {
        self.agents.get(id)
    }

    pub fn ordered(&self) -> impl Iterator<Item = &AgentView> {
        self.order.iter().filter_map(|id| self.agents.get(id))
    }

    pub fn task_counts(&self) -> TaskCounts {
        let mut c = TaskCounts { total: self.tasks.len(), ..TaskCounts::default() };
        for t in &self.tasks {
            match t.status {
                TaskStatus::Done => c.done += 1,
                TaskStatus::InProgress => c.running += 1,
                TaskStatus::Failed => c.failed += 1,
                TaskStatus::Pending => c.pending += 1,
            }
        }
        c
    }

    pub fn deepest_context(&self) -> Option<(String, f64)> {
        self.ordered().map(|a| (a.id.clone(), a.ctx_pct())).max_by(|a, b| a.1.total_cmp(&b.1))
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TaskCounts {
    pub total: usize,
    pub done: usize,
    pub running: usize,
    pub failed: usize,
    pub pending: usize,
}

fn apply_to_agent(a: &mut AgentView, ae: &AgentEvent, fresh: u64, touched: &mut Vec<(String, Touch)>, bump_epoch: &mut bool, changed: &mut bool) {
    let call_id = ae.call_id.as_deref();
    // Live-view events first: they carry their own detail and don't mean "the agent moved on".
    match ae.kind.as_str() {
        "tool_output" => {
            if let Some(i) = find_tool(a, call_id) {
                if let ItemKind::Tool { live, .. } = &mut a.items[i].kind {
                    *live = Some(ae.payload.split('\n').map(String::from).collect());
                }
            }
            return;
        }
        "todo" => {
            let todos = ae.todos.clone().unwrap_or_default();
            let done = todos.iter().filter(|t| t.status == "done").count();
            if todos.is_empty() {
                a.todos = None;
            } else if done == todos.len() {
                a.todos = None;
                a.items.push(Item { id: fresh, time: ae.time, kind: ItemKind::PlanDone { steps: todos.len() } });
            } else {
                a.todos = Some(todos);
            }
            return;
        }
        "tool_end" => {
            if let Some(i) = find_tool(a, call_id) {
                if let ItemKind::Tool { status, duration_ms, live, .. } = &mut a.items[i].kind {
                    *status = if ae.ok == Some(false) { ToolStatus::Fail } else { ToolStatus::Ok };
                    if ae.duration_ms.is_some() {
                        *duration_ms = ae.duration_ms;
                    }
                    *live = None;
                }
            }
            return;
        }
        _ => {}
    }

    let phase_end = ae.phase.as_deref() == Some("end");

    // A tool call starting.
    if ae.kind == "tool_call" && !phase_end {
        let (name, args) = parse_call(&ae.payload);
        let tool = ae.tool.clone().unwrap_or(name);
        if tool == "todo" {
            return;
        }
        if !matches!(a.status, AgentStatus::Done | AgentStatus::Failed) {
            a.status = AgentStatus::Working;
        }
        close_streaming(a);
        settle_running(a, ae.time, call_id);
        let (verb, target) = describe_call(&tool, &args);
        if tool == "read_file" && !target.is_empty() {
            touched.push((target.clone(), Touch::Read));
        }
        a.activity = truncate(format!("{verb} {target}").trim(), 60);
        a.items.push(Item {
            id: fresh,
            time: ae.time,
            kind: ItemKind::Tool {
                call_id: ae.call_id.clone(),
                tool,
                verb,
                target,
                status: ToolStatus::Running,
                started_at: ae.time,
                duration_ms: None,
                live: None,
                outcome: None,
                error: None,
            },
        });
        cap_items(&mut a.items);
        return;
    }

    // A tool call ending, with its result.
    if phase_end {
        let i = find_tool(a, call_id);
        let (running_id, running_tool, running_target) = match i.map(|i| &a.items[i]) {
            Some(Item { id, kind: ItemKind::Tool { tool, target, .. }, .. }) => (Some(*id), Some(tool.clone()), Some(target.clone())),
            _ => (None, None, None),
        };
        if ae.kind == "file_edit" {
            if let Some(path) = &ae.path {
                *bump_epoch = true;
                let has_diff = ae.added.unwrap_or(0) > 0 || ae.removed.unwrap_or(0) > 0 || ae.hunks.as_ref().is_some_and(|h| !h.is_empty());
                if has_diff {
                    let created = is_create(ae);
                    touched.push((path.clone(), if created { Touch::Added } else { Touch::Modified }));
                    *changed = true;
                    let item = Item {
                        id: running_id.unwrap_or(fresh),
                        time: ae.time,
                        kind: ItemKind::Diff {
                            call_id: ae.call_id.clone(),
                            path: path.clone(),
                            created,
                            added: ae.added.unwrap_or(0),
                            removed: ae.removed.unwrap_or(0),
                            hunks: ae.hunks.clone().unwrap_or_default(),
                            more: ae.more.unwrap_or(0),
                            duration_ms: ae.duration_ms,
                        },
                    };
                    place(a, i, item);
                    a.activity = truncate(&format!("{} {}", if created { "Created" } else { "Updated" }, path), 60);
                    return;
                }
                // A rewind/restore: a file changed without a diff. Say so plainly.
                touched.push((path.clone(), Touch::Modified));
                let text = match ae.payload.split_once(" → ") {
                    Some((head, rest)) if !head.contains(char::is_whitespace) => rest.to_string(),
                    _ => ae.payload.clone(),
                };
                match i {
                    Some(i) => {
                        if let ItemKind::Tool { status, duration_ms, outcome, .. } = &mut a.items[i].kind {
                            *status = ToolStatus::Ok;
                            *duration_ms = ae.duration_ms;
                            *outcome = Some(text);
                        }
                    }
                    None => a.items.push(Item { id: fresh, time: ae.time, kind: ItemKind::Note { tone: NoteTone::Info, text, key_error: false } }),
                }
                return;
            }
        }
        if ae.tool.as_deref() == Some("shell") || running_tool.as_deref() == Some("shell") {
            let item = Item {
                id: running_id.unwrap_or(fresh),
                time: ae.time,
                kind: ItemKind::Shell {
                    call_id: ae.call_id.clone(),
                    command: running_target.filter(|t| !t.is_empty()).unwrap_or_else(|| "command".into()),
                    ok: ae.kind != "error" && ae.ok != Some(false),
                    duration_ms: ae.duration_ms.unwrap_or(0),
                    outcome: ae.outcome.clone(),
                    body: ae.body.clone().or_else(|| ae.head.clone()).unwrap_or_default(),
                    lines: ae.lines.unwrap_or(0),
                    exit_code: ae.exit_code,
                },
            };
            place(a, i, item);
            if ae.kind == "error" {
                a.status = AgentStatus::Failed;
            }
            return;
        }
        if ae.kind == "error" {
            let n = note_for("error", &ae.payload);
            match i {
                Some(i) => {
                    if let ItemKind::Tool { status, duration_ms, error, live, .. } = &mut a.items[i].kind {
                        *status = ToolStatus::Fail;
                        *duration_ms = ae.duration_ms;
                        *error = Some(n.map(|n| n.text).unwrap_or_else(|| ae.payload.clone()));
                        *live = None;
                    }
                }
                None => {
                    if let Some(n) = n {
                        a.items.push(Item { id: fresh, time: ae.time, kind: ItemKind::Note { tone: n.tone, text: n.text, key_error: n.key_error } });
                    }
                }
            }
            a.status = AgentStatus::Failed;
            return;
        }
        if let Some(i) = i {
            if let ItemKind::Tool { status, duration_ms, outcome, live, .. } = &mut a.items[i].kind {
                *status = if ae.ok == Some(false) { ToolStatus::Fail } else { ToolStatus::Ok };
                *duration_ms = ae.duration_ms;
                *outcome = ae.outcome.clone();
                *live = None;
            }
        }
        return;
    }

    // Everything else: status, streamed text, discrete notes.
    match ae.kind.as_str() {
        "delta" | "message" | "thought" => {
            if !matches!(a.status, AgentStatus::Done | AgentStatus::Failed) {
                a.status = AgentStatus::Working;
            }
        }
        "done" => {
            if a.status == AgentStatus::Working {
                a.status = AgentStatus::Idle;
            }
        }
        "error" => a.status = AgentStatus::Failed,
        _ => {}
    }
    if ae.kind != "delta" {
        settle_running(a, ae.time, None);
    }

    match ae.kind.as_str() {
        "delta" => {
            if let Some(Item { kind: ItemKind::Text { text, streaming: true }, .. }) = a.items.last_mut() {
                text.push_str(&ae.payload);
            } else {
                a.items.push(Item { id: fresh, time: ae.time, kind: ItemKind::Text { text: ae.payload.clone(), streaming: true } });
            }
            cap_items(&mut a.items);
            return;
        }
        "message" => {
            // The final text of a turn the deltas already streamed: replace, don't repeat.
            if let Some(Item { kind: ItemKind::Text { text, streaming }, .. }) = a.items.last_mut().filter(|it| matches!(it.kind, ItemKind::Text { streaming: true, .. })) {
                *text = ae.payload.clone();
                *streaming = false;
            } else if let Some(rest) = ae.payload.strip_prefix("[from user] ") {
                a.items.push(Item { id: fresh, time: ae.time, kind: ItemKind::Note { tone: NoteTone::User, text: rest.to_string(), key_error: false } });
            } else if !ae.payload.trim().is_empty() {
                a.items.push(Item { id: fresh, time: ae.time, kind: ItemKind::Text { text: ae.payload.clone(), streaming: false } });
            }
            if let Some(first) = ae.payload.lines().find(|l| !l.trim().is_empty()) {
                let clean: String = first.chars().filter(|c| !matches!(c, '#' | '*' | '`')).collect();
                a.activity = truncate(clean.trim(), 60);
            }
            cap_items(&mut a.items);
            return;
        }
        "done" => {
            close_streaming(a);
            return;
        }
        _ => {}
    }
    close_streaming(a);
    // niti's acceptance checks on a local agent's work: a checklist card, not a line of text.
    if ae.protocol.as_deref() == Some("checks") {
        if let Some(checks) = ae.checks.clone().filter(|c| !c.is_empty()) {
            let failing = checks.iter().filter(|c| !c.ok).count();
            a.items.push(Item { id: fresh, time: ae.time, kind: ItemKind::Checks { checks } });
            a.activity = if failing > 0 { format!("{failing} check{} to fix", if failing > 1 { "s" } else { "" }) } else { "checks pass".into() };
            cap_items(&mut a.items);
            return;
        }
    }
    let Some(n) = note_for(&ae.kind, &ae.payload) else { return };
    a.activity = truncate(&n.text, 60);
    a.items.push(Item { id: fresh, time: ae.time, kind: ItemKind::Note { tone: n.tone, text: n.text, key_error: n.key_error } });
    if ae.kind == "file_edit" {
        if let Some(p) = &ae.path {
            touched.push((p.clone(), Touch::Modified));
            *bump_epoch = true;
        }
    }
    cap_items(&mut a.items);
}

fn place(a: &mut AgentView, at: Option<usize>, item: Item) {
    match at {
        Some(i) => a.items[i] = item,
        None => a.items.push(item),
    }
}

// --- render-time grouping ------------------------------------------------------------------

/// A run of finished, same-verb, non-edit tool calls reads as one line ("Read 3 files"), the
/// TUI's collapsed view. Running calls, failures, diffs and shells stay single.
pub enum RenderItem<'a> {
    One(&'a Item),
    Group { id: u64, verb: String, items: Vec<&'a Item>, duration_ms: i64 },
}

const GROUPABLE: &[&str] = &["Read", "List", "Find", "Search", "Inspect", "Check", "Recall", "Remember"];

pub fn group_items(items: &[Item]) -> Vec<RenderItem<'_>> {
    let mut out: Vec<RenderItem> = Vec::new();
    for it in items {
        if let ItemKind::Tool { status: ToolStatus::Ok, verb, duration_ms, .. } = &it.kind {
            if GROUPABLE.contains(&verb.as_str()) {
                let d = duration_ms.unwrap_or(0);
                match out.last_mut() {
                    Some(RenderItem::Group { verb: gv, items, duration_ms, .. }) if gv == verb => {
                        items.push(it);
                        *duration_ms += d;
                        continue;
                    }
                    Some(RenderItem::One(prev)) => {
                        if let ItemKind::Tool { status: ToolStatus::Ok, verb: pv, duration_ms: pd, .. } = &prev.kind {
                            if pv == verb {
                                let group = RenderItem::Group { id: prev.id, verb: verb.clone(), items: vec![*prev, it], duration_ms: pd.unwrap_or(0) + d };
                                *out.last_mut().expect("matched above") = group;
                                continue;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        out.push(RenderItem::One(it));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> SessionState {
        let info: SessionInfo = serde_json::from_str(
            r#"{"agents":[{"id":"lead","provider":"x","model":"m","role":"lead","systemPrompt":"","lead":true},{"id":"coder","provider":"x","model":"m","role":"coder","systemPrompt":""}],"tasks":[],"lastSeq":0,"running":false,"root":"/p"}"#,
        )
        .unwrap();
        SessionState::from_session(info, None)
    }

    fn ev(json: &str) -> ServerEvent {
        ServerEvent::parse(json).unwrap()
    }

    #[test]
    fn streams_then_replaces_with_final_message() {
        let mut s = session();
        s.apply_event(ev(r#"{"kind":"agent_event","seq":1,"time":1,"event":{"agentId":"coder","type":"delta","payload":"Hel","time":1}}"#));
        s.apply_event(ev(r#"{"kind":"agent_event","seq":2,"time":2,"event":{"agentId":"coder","type":"delta","payload":"lo","time":2}}"#));
        let a = s.agent("coder").unwrap();
        assert_eq!(a.items.len(), 1);
        assert!(matches!(&a.items[0].kind, ItemKind::Text { text, streaming: true } if text == "Hello"));
        s.apply_event(ev(r#"{"kind":"agent_event","seq":3,"time":3,"event":{"agentId":"coder","type":"message","payload":"Hello!","time":3}}"#));
        let a = s.agent("coder").unwrap();
        assert!(matches!(&a.items[0].kind, ItemKind::Text { text, streaming: false } if text == "Hello!"));
        assert_eq!(s.last_seq, 3);
    }

    #[test]
    fn tool_call_becomes_diff() {
        let mut s = session();
        s.apply_event(ev(r#"{"kind":"agent_event","seq":1,"time":1,"event":{"agentId":"coder","type":"tool_call","payload":"edit {\"path\":\"a.ts\"}","callId":"c1","time":1}}"#));
        assert_eq!(s.agent("coder").unwrap().status, AgentStatus::Working);
        s.apply_event(ev(r#"{"kind":"agent_event","seq":2,"time":2,"event":{"agentId":"coder","type":"file_edit","phase":"end","payload":"","path":"a.ts","callId":"c1","added":1,"removed":0,"hunks":[{"lines":[{"k":" ","t":"x","o":1,"n":1},{"k":"+","t":"y","n":2}]}],"time":2}}"#));
        let a = s.agent("coder").unwrap();
        assert_eq!(a.items.len(), 1);
        assert!(matches!(&a.items[0].kind, ItemKind::Diff { path, created: false, .. } if path == "a.ts"));
        assert_eq!(s.touched.get("a.ts"), Some(&Touch::Modified));
        assert_eq!(s.changed_lines.get("a.ts"), Some(&vec![2]));
    }

    #[test]
    fn groups_reads() {
        let mut s = session();
        for (i, p) in ["a", "b", "c"].iter().enumerate() {
            let n = i as i64 * 2 + 1;
            s.apply_event(ev(&format!(r#"{{"kind":"agent_event","seq":{n},"time":{n},"event":{{"agentId":"coder","type":"tool_call","payload":"read_file {{\"path\":\"{p}\"}}","callId":"r{i}","time":{n}}}}}"#)));
            s.apply_event(ev(&format!(r#"{{"kind":"agent_event","seq":{},"time":{n},"event":{{"agentId":"coder","type":"tool_end","callId":"r{i}","payload":"","ok":true,"time":{n}}}}}"#, n + 1)));
        }
        let a = s.agent("coder").unwrap();
        let g = group_items(&a.items);
        assert_eq!(g.len(), 1);
        assert!(matches!(&g[0], RenderItem::Group { items, .. } if items.len() == 3));
    }

    #[test]
    fn plan_and_progress() {
        let mut s = session();
        s.apply_event(ev(r#"{"kind":"orchestration","seq":1,"time":1,"event":{"type":"plan","goal":"g","tasks":[{"id":"t1","description":"d","role":"coder","dependsOn":[]}],"time":1}}"#));
        s.apply_event(ev(r#"{"kind":"orchestration","seq":2,"time":2,"event":{"type":"task_started","taskId":"t1","role":"coder","time":2}}"#));
        assert_eq!(s.tasks[0].status, TaskStatus::InProgress);
        s.apply_event(ev(r#"{"kind":"orchestration","seq":3,"time":3,"event":{"type":"task_done","taskId":"t1","role":"coder","ok":true,"completed":1,"total":1,"time":3}}"#));
        assert_eq!(s.tasks[0].status, TaskStatus::Done);
        assert_eq!(s.progress, 100.0);
    }

    #[test]
    fn steer_prefers_working() {
        let mut s = session();
        assert_eq!(s.steer_target(None).as_deref(), Some("lead"));
        s.apply_event(ev(r#"{"kind":"agent_event","seq":1,"time":1,"event":{"agentId":"coder","type":"delta","payload":"x","time":1}}"#));
        assert_eq!(s.steer_target(None).as_deref(), Some("coder"));
    }

    #[test]
    fn reset_keeps_roster() {
        let mut s = session();
        s.apply_event(ev(r#"{"kind":"agent_event","seq":1,"time":1,"event":{"agentId":"coder","type":"delta","payload":"x","time":1}}"#));
        s.apply_event(ev(r#"{"kind":"session_reset","seq":2,"time":2}"#));
        assert_eq!(s.order.len(), 2);
        assert!(s.agent("coder").unwrap().items.is_empty());
        assert_eq!(s.status, "session cleared");
    }
}
