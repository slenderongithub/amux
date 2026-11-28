//! A running project: its niti-core, the event stream folded into `SessionState`, and everything
//! the pages share: the Electron app's UI store (niti-app/.../store/ui.ts) and actions
//! (lib/actions.ts). The shell around the pages is drawn in `shell`.

use futures::StreamExt as _;
use gpui::*;
use gpui_component::input::{InputEvent, TextareaState};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use super::app::{AppView, PrefsGlobal, ToastKind, prefs, update_prefs};
use super::kit::ReduceMotion;
use crate::core::api::Api;
use crate::core::process::{Core, ServerInfo};
use crate::core::sse::{self, Stream};
use crate::core::types::*;
use crate::state::reducer::{AgentStatus, SessionState};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Page {
    Session,
    Tasks,
    Tokens,
    Graph,
    Dashboard,
    Models,
    Settings,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Session => "Session",
            Page::Tasks => "Tasks",
            Page::Tokens => "Tokens",
            Page::Graph => "Graph",
            Page::Dashboard => "Dashboard",
            Page::Models => "Models",
            Page::Settings => "Settings",
        }
    }
}

/// The nav's pages, their icons and shortcuts.
pub const NAV: &[(Page, &str, &str)] = &[
    (Page::Session, "messages", "1"),
    (Page::Tasks, "list-todo", "2"),
    (Page::Tokens, "coins", "3"),
    (Page::Graph, "waypoints", "4"),
    (Page::Dashboard, "layout-dashboard", "5"),
    (Page::Models, "boxes", "6"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Build,
    Plan,
}

impl Mode {
    pub fn wire(self) -> &'static str {
        match self {
            Mode::Build => "build",
            Mode::Plan => "plan",
        }
    }
}

/// Who the composer's text goes to: the team (the lead plans), niti's pick mid-run, everyone
/// working, or one agent.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Target {
    Team,
    Auto,
    Broadcast,
    Agent(String),
}

pub struct Output {
    pub title: SharedString,
    pub body: SharedString,
    pub mono: bool,
}

/// One app-wide confirm dialog: a question and its answers.
pub type OnAnswer = Box<dyn Fn(Answer, &mut Workspace, &mut Window, &mut Context<Workspace>)>;

pub struct Confirm {
    pub title: SharedString,
    pub description: SharedString,
    pub confirm: SharedString,
    pub alt: Option<SharedString>,
    pub destructive: bool,
    pub on_answer: OnAnswer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Confirm,
    Alt,
    Cancel,
}

pub struct CoreExit {
    pub code: Option<i32>,
    pub log_tail: String,
}

pub struct Workspace {
    pub core: Arc<Core>,
    pub api: Api,
    pub info: SessionInfo,
    pub s: SessionState,
    _stream: Stream,
    pub app: WeakEntity<AppView>,
    pub focus_handle: FocusHandle,
    // --- the UI store ---
    pub page: Page,
    pub sidebar_collapsed: bool,
    pub focus_mode: bool,
    pub context_pane: bool,
    pub focused_agent: Option<String>,
    pub palette_open: bool,
    pub shortcuts_open: bool,
    pub model_picker_open: bool,
    pub open_files: Vec<String>,
    pub active_file: Option<String>,
    // --- the composer ---
    pub mode: Mode,
    pub target: Target,
    pub interrupt: bool,
    pub composer: Entity<TextareaState>,
    pub history: Vec<String>,
    pub history_at: Option<usize>,
    pub commands: Vec<CommandInfo>,
    // --- overlays ---
    pub output: Option<Output>,
    pub confirm: Option<Confirm>,
    pub core_exit: Option<CoreExit>,
    pending_toasts: Vec<(ToastKind, SharedString, Option<String>)>,
    // --- what the pages keep between visits ---
    pub pages: HashMap<Page, AnyView>,
    pub notified_summary: Option<i64>,
    pub badge: usize,
    pub sess: super::session::SessionUi,
    pub editors: super::editor::Editors,
    pub appr: super::approvals::ApprovalUi,
    pub pal: super::palette::PaletteUi,
    pub tasks_ui: super::tasks::TasksUi,
    pub tok: super::tokens_page::TokensUi,
    pub dash: super::dashboard::DashUi,
    _subs: Vec<Subscription>,
    /// NITI_DESKTOP_SMOKE / NITI_DESKTOP_TOUR: the real app drives itself.
    pub harness: Option<super::harness::Harness>,
    /// Demo mode's model catalogue, for the Models page to show whenever it's created.
    pub demo_models: Option<crate::core::types::CatalogResult>,
}

actions!(
    niti,
    [GoSession, GoTasks, GoTokens, GoGraph, GoDashboard, GoModels, GoSettings, TogglePalette, ToggleSidebar, ToggleFocusMode, ToggleShortcuts, ModelPicker, PromptHistory, ToggleMode, StopRun, CloseProject, NewWindow, FocusAgent1, FocusAgent2, FocusAgent3, FocusAgent4, FocusAgent5, FocusAgent6, FocusAgent7, FocusAgent8, FocusAgent9, Dismiss]
);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-1", GoSession, Some("Workspace")),
        KeyBinding::new("cmd-2", GoTasks, Some("Workspace")),
        KeyBinding::new("cmd-3", GoTokens, Some("Workspace")),
        KeyBinding::new("cmd-4", GoGraph, Some("Workspace")),
        KeyBinding::new("cmd-5", GoDashboard, Some("Workspace")),
        KeyBinding::new("cmd-6", GoModels, Some("Workspace")),
        KeyBinding::new("cmd-7", GoSettings, Some("Workspace")),
        KeyBinding::new("cmd-,", GoSettings, Some("Workspace")),
        KeyBinding::new("cmd-k", TogglePalette, Some("Workspace")),
        KeyBinding::new("cmd-b", ToggleSidebar, Some("Workspace")),
        KeyBinding::new("cmd-.", ToggleFocusMode, Some("Workspace")),
        KeyBinding::new("cmd-/", ToggleShortcuts, Some("Workspace")),
        KeyBinding::new("f1", ToggleShortcuts, Some("Workspace")),
        KeyBinding::new("cmd-l", ModelPicker, Some("Workspace")),
        KeyBinding::new("cmd-r", PromptHistory, Some("Workspace")),
        KeyBinding::new("shift-tab", ToggleMode, Some("Workspace")),
        KeyBinding::new("cmd-shift-w", CloseProject, Some("Workspace")),
        KeyBinding::new("cmd-shift-n", NewWindow, None),
        KeyBinding::new("escape", Dismiss, Some("Workspace")),
        KeyBinding::new("alt-1", FocusAgent1, Some("Workspace")),
        KeyBinding::new("alt-2", FocusAgent2, Some("Workspace")),
        KeyBinding::new("alt-3", FocusAgent3, Some("Workspace")),
        KeyBinding::new("alt-4", FocusAgent4, Some("Workspace")),
        KeyBinding::new("alt-5", FocusAgent5, Some("Workspace")),
        KeyBinding::new("alt-6", FocusAgent6, Some("Workspace")),
        KeyBinding::new("alt-7", FocusAgent7, Some("Workspace")),
        KeyBinding::new("alt-8", FocusAgent8, Some("Workspace")),
        KeyBinding::new("alt-9", FocusAgent9, Some("Workspace")),
    ]);
}

/// The macOS menu bar, the Electron app's template.
pub fn set_menus(cx: &mut App) {
    use super::app::OpenFolder;
    cx.set_menus(vec![
        Menu { name: "niti".into(), items: vec![MenuItem::action("Settings…", GoSettings), MenuItem::separator(), MenuItem::action("Quit niti", super::Quit)], disabled: false },
        Menu {
            name: "File".into(),
            items: vec![MenuItem::action("Open Folder…", OpenFolder), MenuItem::action("New Window", NewWindow), MenuItem::separator(), MenuItem::action("Close Project", CloseProject)],
            disabled: false,
        },
        Menu {
            name: "View".into(),
            items: vec![
                MenuItem::action("Command Palette…", TogglePalette),
                MenuItem::separator(),
                MenuItem::action("Session", GoSession),
                MenuItem::action("Tasks", GoTasks),
                MenuItem::action("Tokens", GoTokens),
                MenuItem::action("Graph", GoGraph),
                MenuItem::action("Dashboard", GoDashboard),
                MenuItem::action("Models", GoModels),
                MenuItem::action("Settings", GoSettings),
                MenuItem::separator(),
                MenuItem::action("Toggle Sidebar", ToggleSidebar),
                MenuItem::action("Focus Mode", ToggleFocusMode),
            ],
            disabled: false,
        },
        Menu { name: "Help".into(), items: vec![MenuItem::action("Keyboard Shortcuts", ToggleShortcuts)], disabled: false },
    ]);
}

impl Workspace {
    pub fn new(core: Arc<Core>, info: ServerInfo, session: SessionInfo, app: WeakEntity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Workspace {
        let api = Api::new(&info.url, &info.token);
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<ServerEvent>();
        // Replay from 0: a core that was already running still holds the run in its ring buffer,
        // and the transcript rebuilds from it.
        let stream = sse::open({ let api = api.clone(); move |from| api.events_url(from) }, 0, tx);

        // The event pump: everything waiting is applied at once, then one render.
        cx.spawn(async move |this, cx| {
            while let Some(first) = rx.next().await {
                let mut batch = vec![first];
                while let Ok(more) = rx.try_recv() {
                    batch.push(more);
                }
                if this.update(cx, |this, cx| this.apply(batch, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        // The core going away mid-session: say so, with why.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let alive = this.update(cx, |this, cx| {
                if this.core_exit.is_none() && !this.core.alive() {
                    this.core_exit = Some(CoreExit { code: None, log_tail: this.core.log_tail(40) });
                    cx.notify();
                }
                // The approvals' countdowns tick once a second.
                if !this.s.approvals.is_empty() {
                    cx.notify();
                }
            });
            if alive.is_err() {
                break;
            }
        })
        .detach();

        let composer = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 10).submit_on_enter(true).placeholder("What should the team build?"));
        let sub = cx.subscribe_in(&composer, window, |this, _, ev: &InputEvent, window, cx| {
            match ev {
                InputEvent::PressEnter { secondary: false, .. } => super::session::on_enter(this, window, cx),
                InputEvent::Change => {
                    this.sess.menu_sel = this.sess.menu_sel.min(50);
                    this.history_at = this.history_at.filter(|i| this.history.get(*i).map(|h| h.as_str()) == Some(this.composer.read(cx).value().as_ref()));
                }
                _ => {}
            }
            cx.notify();
        });

        let reduce = session.prefs.reduce_motion;
        cx.set_global(ReduceMotion(reduce));
        let p = prefs(cx).clone();
        let ws = Workspace {
            core,
            api: api.clone(),
            s: SessionState::from_session(session.clone(), None),
            info: session,
            _stream: stream,
            app,
            focus_handle: cx.focus_handle(),
            page: Page::Session,
            sidebar_collapsed: p.sidebar_collapsed,
            focus_mode: false,
            context_pane: p.context_pane,
            focused_agent: None,
            palette_open: false,
            shortcuts_open: false,
            model_picker_open: false,
            open_files: Vec::new(),
            active_file: None,
            mode: Mode::Build,
            target: Target::Auto,
            interrupt: false,
            composer,
            history: Vec::new(),
            history_at: None,
            commands: Vec::new(),
            output: None,
            confirm: None,
            core_exit: None,
            pending_toasts: Vec::new(),
            pages: HashMap::new(),
            notified_summary: None,
            badge: 0,
            sess: super::session::SessionUi::new(window, cx),
            editors: super::editor::Editors::default(),
            appr: super::approvals::ApprovalUi::new(window, cx),
            pal: super::palette::PaletteUi::new(window, cx),
            tasks_ui: super::tasks::TasksUi::default(),
            tok: super::tokens_page::TokensUi::default(),
            dash: super::dashboard::DashUi::new(window, cx),
            _subs: vec![sub],
            harness: super::harness::Harness::from_env(),
            demo_models: None,
        };
        ws.call(cx, |api| api.commands(), |this, r, cx| {
            if let Ok(c) = r {
                this.commands = c;
                cx.notify();
            }
        });
        ws.composer.update(cx, |c, cx| c.focus(window, cx));
        if ws.harness.is_some() {
            super::harness::start(cx);
        }
        ws
    }

    /// Runs a blocking API call off the main thread, then `done` on it.
    pub fn call<T: Send + 'static>(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&Api) -> anyhow::Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, anyhow::Result<T>, &mut Context<Self>) + 'static,
    ) {
        let api = self.api.clone();
        let task = cx.background_executor().spawn(async move { f(&api) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |this, cx| done(this, r, cx));
        })
        .detach();
    }

    pub fn refresh_session(&mut self, cx: &mut Context<Self>) {
        self.call(cx, |api| api.session(), |this, r, cx| match r {
            Ok(info) => {
                this.s = SessionState::from_session(info.clone(), Some(&this.s));
                cx.set_global(ReduceMotion(info.prefs.reduce_motion));
                this.info = info;
                if let Some(f) = &this.focused_agent
                    && !this.s.agents.contains_key(f) {
                        this.focused_agent = None;
                    }
                cx.notify();
            }
            Err(e) => this.toast(ToastKind::Error, e.to_string(), None, cx),
        });
    }

    fn apply(&mut self, batch: Vec<ServerEvent>, cx: &mut Context<Self>) {
        self.s.apply_events(batch);
        self.notifications(cx);
        if let Some(h) = self.harness.as_mut() {
            h.on_events();
        }
        cx.notify();
    }

    /// A long run finishing while you're elsewhere earns a system notification (notifyOnDone,
    /// the TUI's rule: 20s or longer); pending approvals show on the dock badge.
    fn notifications(&mut self, cx: &mut Context<Self>) {
        let n = self.s.approvals.len();
        if n != self.badge {
            self.badge = n;
            super::platform::set_badge(n);
        }
        let Some(run) = self.s.runs.last() else { return };
        if self.notified_summary == Some(run.at) {
            return;
        }
        self.notified_summary = Some(run.at);
        let sum = &run.summary;
        let live = self.s.goal_status.as_ref().is_some_and(|g| g.live());
        if self.info.prefs.notify_on_done && sum.duration_ms >= 20_000 && !live && !cx.windows().iter().any(|w| w.update(cx, |_, w, _| w.is_window_active()).unwrap_or(false)) {
            let title = if sum.cancelled { "Run cancelled" } else if sum.ok { "Done" } else { "Finished with failures" };
            super::platform::notify(&format!("niti · {title}"), &format!("{} — {}", sum.goal.chars().take(80).collect::<String>(), crate::state::humanize::fmt_dur(sum.duration_ms)));
        }
    }

    // --- toasts, the pager, the confirm dialog -------------------------------------------

    pub fn toast(&mut self, kind: ToastKind, title: impl Into<SharedString>, body: Option<String>, cx: &mut Context<Self>) {
        self.pending_toasts.push((kind, title.into(), body));
        cx.notify();
    }

    /// Toasts need the window: they wait here for the next frame.
    pub fn flush_toasts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (k, title, body) in std::mem::take(&mut self.pending_toasts) {
            super::app::toast(window, cx, k, title, body);
        }
    }

    pub fn show_output(&mut self, title: impl Into<SharedString>, body: impl Into<SharedString>, mono: bool, cx: &mut Context<Self>) {
        self.output = Some(Output { title: title.into(), body: body.into(), mono });
        cx.notify();
    }

    pub fn ask(&mut self, c: Confirm, cx: &mut Context<Self>) {
        self.confirm = Some(c);
        cx.notify();
    }

    // --- the UI store ----------------------------------------------------------------------

    pub fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        cx.notify();
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        let v = self.sidebar_collapsed;
        update_prefs(cx, |p| p.sidebar_collapsed = v);
        cx.notify();
    }

    pub fn toggle_context_pane(&mut self, open: Option<bool>, cx: &mut Context<Self>) {
        self.context_pane = open.unwrap_or(!self.context_pane);
        let v = self.context_pane;
        update_prefs(cx, |p| p.context_pane = v);
        cx.notify();
    }

    pub fn focus_agent(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        // The composer's target follows focus: focusing an agent mid-run steers to it.
        self.target = match &id {
            Some(a) => Target::Agent(a.clone()),
            None => Target::Auto,
        };
        self.focused_agent = id;
        self.active_file = None;
        cx.notify();
    }

    /// Opens (or focuses) a file as a tab in the session's centre.
    pub fn view_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let p = path.trim_start_matches("./").to_string();
        if !self.open_files.contains(&p) {
            self.open_files.push(p.clone());
        }
        self.active_file = Some(p);
        self.page = Page::Session;
        cx.notify();
    }

    pub fn close_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let i = self.open_files.iter().position(|f| f == path).unwrap_or(0);
        self.open_files.retain(|f| f != path);
        if self.active_file.as_deref() == Some(path) {
            self.active_file = self.open_files.get(i.min(self.open_files.len().saturating_sub(1))).cloned();
        }
        cx.notify();
    }

    // --- sending (lib/actions.ts) ----------------------------------------------------------

    pub fn composer_text(&self, cx: &App) -> String {
        self.composer.read(cx).value().to_string()
    }

    pub fn set_composer(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |c, cx| {
            c.set_value(text.to_string(), window, cx);
            c.focus(window, cx);
        });
    }

    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer_text(cx).trim().to_string();
        if text.is_empty() {
            return;
        }
        self.history.retain(|h| h != &text);
        self.history.push(text.clone());
        self.history_at = None;
        // Plan mode keeps a goal in the box, so sending it again in Build runs that plan.
        let keep = self.mode == Mode::Plan && !is_slash(&text) && !text.starts_with('!') && !self.s.active;
        if !keep {
            self.set_composer("", window, cx);
        }
        self.send(text, cx);
    }

    pub fn send(&mut self, text: String, cx: &mut Context<Self>) {
        if is_slash(&text) {
            return self.run_slash(&text, cx);
        }
        if let Some(cmd) = text.strip_prefix('!') {
            return self.run_shell(cmd.trim().to_string(), cx);
        }
        let s = &self.s;
        let one_agent = matches!(self.target, Target::Agent(_));
        // While a goal is live, text is a note to it, carried into its next round.
        if s.goal_status.as_ref().is_some_and(|g| g.live()) && !(one_agent && s.active) {
            return self.call(cx, move |api| api.run_command("goal", &format!("note {text}")), |this, r, cx| match r {
                Ok(r) if r.ok => this.toast(ToastKind::Success, "Note for the goal", Some(r.message), cx),
                Ok(r) => this.toast(ToastKind::Error, r.message, None, cx),
                Err(e) => this.toast(ToastKind::Error, e.to_string(), None, cx),
            });
        }
        if s.active && self.interrupt && !matches!(self.target, Target::Team | Target::Broadcast) {
            let id = match &self.target {
                Target::Agent(id) => Some(id.clone()),
                _ => s.steer_target(self.focused_agent.as_deref()),
            };
            let Some(id) = id else { return self.toast(ToastKind::Error, "no agent is working right now", None, cx) };
            let name = s.agent(&id).map(|a| a.cfg.role.clone()).unwrap_or(id.clone());
            self.interrupt = false;
            return self.call(cx, move |api| api.interrupt_agent(&id, &text), move |this, r, cx| match r {
                Ok(_) => this.toast(ToastKind::Success, format!("Interrupted {name}"), Some("It stops what it's doing and carries on from your message.".into()), cx),
                Err(e) => this.toast(ToastKind::Error, e.to_string(), None, cx),
            });
        }
        if s.active && self.target != Target::Team {
            let ids: Vec<String> = match &self.target {
                Target::Broadcast => s.working(),
                Target::Agent(id) => vec![id.clone()],
                _ => s.steer_target(self.focused_agent.as_deref()).into_iter().collect(),
            };
            if ids.is_empty() {
                return self.toast(ToastKind::Error, "no agent is working right now", None, cx);
            }
            let names: Vec<String> = ids.iter().map(|id| s.agent(id).map(|a| a.cfg.role.clone()).unwrap_or(id.clone())).collect();
            return self.call(
                cx,
                move |api| {
                    let mut ok = Vec::new();
                    let mut last_err = None;
                    for (i, id) in ids.iter().enumerate() {
                        match api.message_agent(id, &text) {
                            Ok(_) => ok.push(i),
                            Err(e) => last_err = Some(e),
                        }
                    }
                    if ok.is_empty() { Err(last_err.unwrap_or_else(|| anyhow::anyhow!("not delivered"))) } else { Ok(ok) }
                },
                move |this, r, cx| match r {
                    Ok(ok) => this.toast(ToastKind::Success, format!("→ {}", ok.iter().map(|i| names[*i].clone()).collect::<Vec<_>>().join(", ")), Some("They'll read it at their next step.".into()), cx),
                    Err(e) => this.toast(ToastKind::Error, e.to_string(), None, cx),
                },
            );
        }
        if s.active {
            return self.toast(ToastKind::Error, "a run is in progress — steer an agent, or stop the run first", None, cx);
        }
        let mode = self.mode;
        let t = text.clone();
        self.call(cx, move |api| api.prompt(&t, mode.wire()), move |this, r, cx| match r {
            Ok(_) => {
                if mode == Mode::Plan {
                    this.s.planned_goal = text;
                }
                cx.notify();
            }
            Err(e) => this.toast(ToastKind::Error, e.to_string(), None, cx),
        });
    }

    /// Slash commands the app answers itself (the TUI's local set); the rest go to the core.
    pub fn run_slash(&mut self, text: &str, cx: &mut Context<Self>) {
        let body = text.trim().trim_start_matches('/');
        let (name, args) = match body.split_once(char::is_whitespace) {
            Some((n, a)) => (n.to_lowercase(), a.trim().to_string()),
            None => (body.to_lowercase(), String::new()),
        };
        match name.as_str() {
            "quit" | "exit" | "q" => return self.close(cx),
            "settings" | "config" | "status" | "api" | "agents" => return self.go(Page::Settings, cx),
            "usage" | "stats" | "tokens" => return self.go(Page::Tokens, cx),
            "tasks" => return self.go(Page::Tasks, cx),
            "graph" => return self.go(Page::Graph, cx),
            "dashboard" => return self.go(Page::Dashboard, cx),
            "models" => return self.go(Page::Models, cx),
            "help" => return self.show_help(cx),
            "theme" => {
                let a = match args.as_str() {
                    "light" => super::theme::Appearance::Light,
                    "dark" => super::theme::Appearance::Dark,
                    "system" => super::theme::Appearance::System,
                    _ => {
                        if super::theme::tokens(cx).dark { super::theme::Appearance::Light } else { super::theme::Appearance::Dark }
                    }
                };
                super::app::set_appearance(a, None, cx);
                return;
            }
            "model" if args.is_empty() => {
                self.model_picker_open = true;
                return cx.notify();
            }
            "transcript" => {
                let id = args.trim().to_string();
                self.page = Page::Session;
                return self.focus_agent(self.s.agents.contains_key(&id).then_some(id), cx);
            }
            _ => {}
        }
        if !self.commands.is_empty() && !self.commands.iter().any(|c| c.name == name) {
            return self.toast(ToastKind::Error, format!("Unknown command /{name}"), Some("Type / to see what's available.".into()), cx);
        }
        let (n, a) = (name.clone(), args.clone());
        self.call(cx, move |api| api.run_command(&n, &a), move |this, r, cx| match r {
            Ok(r) => {
                match r.view.as_deref() {
                    Some("usage") | Some("stats") => this.go(Page::Tokens, cx),
                    Some("tasks") => this.go(Page::Tasks, cx),
                    Some("graph") => this.go(Page::Graph, cx),
                    _ => {}
                }
                let msg = if r.message.trim().is_empty() { r.error.clone().unwrap_or_default() } else { r.message.trim_end().to_string() };
                if msg.is_empty() {
                    if r.view.is_none() {
                        this.toast(ToastKind::Success, format!("/{name} done"), None, cx);
                    }
                } else if !msg.contains('\n') && msg.len() < 140 {
                    this.toast(if r.ok { ToastKind::Success } else { ToastKind::Error }, msg, None, cx);
                } else {
                    this.show_output(format!("/{name}{}", if args.is_empty() { String::new() } else { format!(" {args}") }), msg, true, cx);
                }
                if ["model", "auto", "manual", "clear", "resume"].contains(&name.as_str()) {
                    this.refresh_session(cx);
                }
            }
            Err(e) => this.toast(ToastKind::Error, format!("/{name} failed"), Some(e.to_string()), cx),
        });
    }

    fn run_shell(&mut self, cmd: String, cx: &mut Context<Self>) {
        let root = self.core.root.clone();
        let c = cmd.clone();
        let task = cx.background_executor().spawn(async move {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
            std::process::Command::new(shell).args(["-lc", &c]).current_dir(root).envs(crate::core::process::user_env()).stdin(std::process::Stdio::null()).output()
        });
        self.toast(ToastKind::Info, format!("$ {cmd}"), None, cx);
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |this, cx| match r {
                Ok(out) => {
                    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
                    text.push_str(&String::from_utf8_lossy(&out.stderr));
                    let code = out.status.code().unwrap_or(-1);
                    let title = if code == 0 { format!("$ {cmd}") } else { format!("$ {cmd}  (exit {code})") };
                    this.show_output(title, if text.trim().is_empty() { "(no output)".to_string() } else { text }, true, cx);
                }
                Err(e) => this.toast(ToastKind::Error, e.to_string(), None, cx),
            });
        })
        .detach();
    }

    pub fn show_help(&mut self, cx: &mut Context<Self>) {
        let mut lines = vec!["Commands".to_string(), String::new()];
        for (n, d) in LOCAL_COMMANDS {
            lines.push(format!("  /{n:<14} {d}"));
        }
        for c in &self.commands {
            if !LOCAL_COMMANDS.iter().any(|(n, _)| *n == c.name) && c.name != "model" {
                lines.push(format!("  /{:<14} {}", c.name, c.description));
            }
        }
        lines.extend(["".into(), "Prefixes".into(), "".into(), "  /command       run a command".into(), "  @path          mention a file".into(), "  !cmd           run a shell command in the project".into(), "".into(), "Press ⌘/ for keyboard shortcuts.".into()]);
        self.show_output("Help", lines.join("\n"), true, cx);
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.call(cx, |api| api.cancel(), |this, r, cx| match r {
            Ok(_) => this.toast(ToastKind::Info, "Stopping after the current step…", None, cx),
            Err(e) => this.toast(ToastKind::Error, e.to_string(), None, cx),
        });
    }

    /// `id` names the request on screen, so an answer can't land on a different one that reached
    /// the front meanwhile. A 409 means another client (the TUI, the phone) answered first.
    pub fn answer(&mut self, ok: bool, scope: Option<&'static str>, edited: Option<serde_json::Value>, id: Option<i64>, cx: &mut Context<Self>) {
        self.call(cx, move |api| api.approve(ok, scope, edited, id), |this, r, cx| {
            if let Err(e) = r {
                let m = e.to_string();
                if m.contains("already") || m.contains("409") {
                    this.toast(ToastKind::Info, "That request was already settled", None, cx);
                } else {
                    this.toast(ToastKind::Error, m, None, cx);
                }
            }
        });
    }

    /// Approve all approves exactly the requests on screen, never a dangerous one.
    pub fn approve_all(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<Option<i64>> = self.s.approvals.iter().filter(|a| !a.dangerous.unwrap_or(false)).map(|a| a.id).collect();
        for id in ids {
            self.answer(true, None, None, id, cx);
        }
    }

    pub fn switch_model(&mut self, agent_id: String, provider_model: String, cx: &mut Context<Self>) {
        let (provider, model) = match provider_model.split_once('/') {
            Some((p, m)) if !p.is_empty() => (p.to_string(), m.to_string()),
            _ => (String::new(), provider_model.clone()),
        };
        let role = self.s.agent(&agent_id).map(|a| a.cfg.role.clone()).unwrap_or(agent_id.clone());
        self.call(cx, move |api| api.switch_model(&agent_id, &provider, &model), move |this, r, cx| match r {
            Ok(_) => {
                this.toast(ToastKind::Success, format!("{role} → {provider_model}"), None, cx);
                this.refresh_session(cx);
            }
            Err(e) => this.toast(ToastKind::Error, e.to_string(), None, cx),
        });
    }

    pub fn set_auto(&mut self, on: bool, cx: &mut Context<Self>) {
        self.call(cx, move |api| api.set_auto(on), move |this, r, cx| match r {
            Ok(_) => {
                this.s.auto = on;
                this.info.auto = on;
                this.toast(ToastKind::Success, if on { "Auto-approve on — risky commands still ask" } else { "Manual approvals — writes and shell ask first" }, None, cx);
            }
            Err(e) => this.toast(ToastKind::Error, e.to_string(), None, cx),
        });
    }

    pub fn set_setting(&mut self, key: &'static str, on: bool, cx: &mut Context<Self>) {
        self.call(cx, move |api| api.set_settings(serde_json::json!({ key: on })), |this, r, cx| match r {
            Ok(_) => this.refresh_session(cx),
            Err(e) => this.toast(ToastKind::Error, e.to_string(), None, cx),
        });
    }

    /// Closing with a goal running asks first.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.s.active {
            return self.ask(
                Confirm {
                    title: "Close this project?".into(),
                    description: "This will stop the running goal.".into(),
                    confirm: "Close project".into(),
                    alt: None,
                    destructive: true,
                    on_answer: Box::new(|a, this, window, cx| {
                        if a == Answer::Confirm {
                            this.close_now(window, cx);
                        }
                    }),
                },
                cx,
            );
        }
        let app = self.app.clone();
        cx.defer(move |cx| {
            if let Some(app) = app.upgrade()
                && let Some(w) = cx.active_window().or_else(|| cx.windows().first().copied()) {
                    let _ = w.update(cx, |_, window, cx| app.update(cx, |a, cx| a.close_project(window, cx)));
                }
        });
    }

    pub fn close_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = self.app.clone();
        cx.defer_in(window, move |_, window, cx| {
            let _ = app.update(cx, |a, cx| a.close_project(window, cx));
        });
    }

    pub fn restart_core(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = self.app.clone();
        cx.defer_in(window, move |_, window, cx| {
            let _ = app.update(cx, |a, cx| a.restart_core(window, cx));
        });
    }

    /// True while anything is working: the composer's stop button and placeholder follow it.
    pub fn running(&self) -> bool {
        self.s.active || self.s.agents.values().any(|a| a.status == AgentStatus::Working)
    }
}

pub const LOCAL_COMMANDS: &[(&str, &str)] = &[
    ("tasks", "open the task board"),
    ("tokens", "token usage and cost"),
    ("graph", "the project's dependency graph"),
    ("dashboard", "mission control for the whole team"),
    ("models", "download and manage models that run on this Mac"),
    ("settings", "settings, team and providers"),
    ("model", "switch an agent's model"),
    ("api", "add or change a provider key"),
    ("theme", "light, dark or system"),
    ("transcript", "focus one agent's transcript"),
    ("help", "commands and shortcuts"),
    ("quit", "close this project"),
];

/// A command name never contains "/": "/Users/me/app.ts is broken" is a prompt, not a command.
pub fn is_slash(t: &str) -> bool {
    let Some(rest) = t.strip_prefix('/') else { return false };
    let name = rest.split(char::is_whitespace).next().unwrap_or("");
    !name.contains('/')
}

pub fn init_globals(cx: &mut App) {
    let p = super::app::Prefs::load();
    cx.set_global(PrefsGlobal(p));
    cx.set_global(ReduceMotion(false));
}

#[cfg(test)]
mod tests {
    #[test]
    fn slash_rule() {
        assert!(super::is_slash("/help"));
        assert!(super::is_slash("/goal ship it"));
        assert!(!super::is_slash("/Users/me/app.ts is broken"));
        assert!(!super::is_slash("hello"));
    }
}
