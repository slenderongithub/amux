//! A running project: its niti-core, the event stream folded into `SessionState`, and the shell
//! around the pages (the rail, the header, the status line, toasts, the output sheet). The
//! composer and the transcript are in `session`; the other pages in `pages`.

use futures::StreamExt as _;
use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::{InputEvent, TextareaState};
use std::sync::Arc;
use std::time::Duration;

use super::app::{AppView, PrefsGlobal, drag_strip, prefs, update_prefs};
use super::kit::{self, ReduceMotion, icon, motion, spring};
use super::theme::{self, Appearance, Tone, tokens};
use crate::core::api::Api;
use crate::core::process::{Core, ServerInfo};
use crate::core::sse::{self, Stream};
use crate::core::types::*;
use crate::state::format::{basename, fmt_cost, fmt_tokens};
use crate::state::reducer::{AgentStatus, SessionState};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Session,
    Overview,
    Tasks,
    Usage,
    Files,
    Models,
    Settings,
}

pub const PAGES: &[(Page, &str, &str, &str)] = &[
    (Page::Session, "messages-square", "Session", "⌘1"),
    (Page::Overview, "layout-dashboard", "Overview", "⌘2"),
    (Page::Tasks, "kanban", "Tasks", "⌘3"),
    (Page::Usage, "coins", "Usage", "⌘4"),
    (Page::Files, "folder-tree", "Files", "⌘5"),
    (Page::Models, "cpu", "Models", "⌘6"),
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

/// Who a message typed mid-run goes to.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Target {
    /// Not running: the team (the lead plans). Running: the agent niti picks.
    Auto,
    Broadcast,
    Agent(String),
}

pub struct Toast {
    pub id: u64,
    pub tone: Tone,
    pub title: SharedString,
    pub body: Option<SharedString>,
}

pub struct Output {
    pub title: SharedString,
    pub body: SharedString,
}

pub struct Workspace {
    pub core: Arc<Core>,
    pub api: Api,
    pub s: SessionState,
    _stream: Stream,
    pub page: Page,
    /// The agent shown alone in the session page, or None for the whole team.
    pub focus: Option<String>,
    pub mode: Mode,
    pub target: Target,
    pub interrupt: bool,
    pub composer: Entity<TextareaState>,
    pub commands: Vec<CommandInfo>,
    pub toasts: Vec<Toast>,
    next_toast: u64,
    pub output: Option<Output>,
    pub history: Vec<String>,
    pub app: WeakEntity<AppView>,
    /// Data the side pages fetch on demand.
    pub stats: Option<Stats>,
    pub files: Option<Vec<String>>,
    pub open_file: Option<(String, Result<String, String>)>,
    pub installed: Option<(Vec<InstalledModel>, Vec<DownloadProgress>)>,
    pub device: Option<LocalDevice>,
    pub credentials: Option<Vec<Credential>>,
    pub providers: Option<Providers>,
    pub focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
    pub(crate) composer_focused: bool,
    /// `NITI_DESKTOP_SMOKE=<goal>`: the real app drives itself through a run and every page.
    smoke: Option<Smoke>,
}

/// The smoke check's script: send the goal, answer what's asked, then show every page in both
/// appearances and report. Only ever set from the environment by the check.
struct Smoke {
    goal: String,
    sent: bool,
    answered: usize,
    touring: bool,
}

actions!(niti, [GoSession, GoOverview, GoTasks, GoUsage, GoFiles, GoModels, GoSettings, StopRun, ToggleMode, ToggleTheme, CloseProject, FocusComposer]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-1", GoSession, None),
        KeyBinding::new("cmd-2", GoOverview, None),
        KeyBinding::new("cmd-3", GoTasks, None),
        KeyBinding::new("cmd-4", GoUsage, None),
        KeyBinding::new("cmd-5", GoFiles, None),
        KeyBinding::new("cmd-6", GoModels, None),
        KeyBinding::new("cmd-7", GoSettings, None),
        KeyBinding::new("cmd-,", GoSettings, None),
        KeyBinding::new("cmd-.", StopRun, None),
        KeyBinding::new("shift-tab", ToggleMode, Some("Workspace")),
        KeyBinding::new("cmd-shift-l", ToggleTheme, None),
        KeyBinding::new("cmd-w", CloseProject, None),
        KeyBinding::new("cmd-l", FocusComposer, None),
    ]);
}

impl Workspace {
    pub fn new(core: Arc<Core>, info: ServerInfo, app: WeakEntity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Workspace {
        let api = Api::new(&info.url, &info.token);
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<ServerEvent>();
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

        // The approvals' countdowns tick once a second, and only while one is on screen.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let alive = this.update(cx, |this, cx| {
                if this.s.approvals.iter().any(|a| a.expires_at.is_some()) {
                    cx.notify();
                }
            });
            if alive.is_err() {
                break;
            }
        })
        .detach();

        let composer = cx.new(|cx| {
            TextareaState::new(window, cx).auto_grow(1, 10).submit_on_enter(true).placeholder("Ask the team to build something…")
        });
        let sub = cx.subscribe_in(&composer, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.submit(window, cx),
            InputEvent::Focus => {
                this.composer_focused = true;
                cx.notify();
            }
            InputEvent::Blur => {
                this.composer_focused = false;
                cx.notify();
            }
            InputEvent::Change => cx.notify(),
        });

        let mut ws = Workspace {
            core,
            api,
            s: SessionState::default(),
            _stream: stream,
            page: Page::Session,
            focus: None,
            mode: Mode::Build,
            target: Target::Auto,
            interrupt: false,
            composer,
            commands: Vec::new(),
            toasts: Vec::new(),
            next_toast: 1,
            output: None,
            history: Vec::new(),
            app,
            stats: None,
            files: None,
            open_file: None,
            installed: None,
            device: None,
            credentials: None,
            providers: None,
            focus_handle: cx.focus_handle(),
            _subs: vec![sub],
            composer_focused: false,
            smoke: std::env::var("NITI_DESKTOP_SMOKE").ok().filter(|g| !g.is_empty()).map(|goal| Smoke { goal, sent: false, answered: 0, touring: false }),
        };
        ws.refresh_session(cx);
        ws.call(cx, |api| api.commands(), |this, r, cx| {
            if let Ok(c) = r {
                this.commands = c;
                cx.notify();
            }
        });
        ws.composer.update(cx, |c, cx| c.focus(window, cx));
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
                let prev = this.s.ready.then(|| this.s.clone());
                this.s = SessionState::from_session(info, prev.as_ref());
                if let Some(f) = &this.focus
                    && !this.s.agents.contains_key(f) {
                        this.focus = None;
                    }
                cx.notify();
            }
            Err(e) => this.toast(Tone::Danger, "Couldn't load the session", Some(e.to_string()), cx),
        });
    }

    fn apply(&mut self, batch: Vec<ServerEvent>, cx: &mut Context<Self>) {
        let was_active = self.s.active;
        let had_approvals = self.s.approvals.len();
        let epoch = self.s.file_epoch;
        self.s.apply_events(batch);
        if !self.s.online && !self.core.alive() {
            self.s.status = "niti-core stopped".into();
        }
        if was_active && !self.s.active {
            self.stats = None; // the run changed the history
        }
        if self.s.file_epoch != epoch {
            self.files = None;
        }
        if self.s.approvals.len() > had_approvals {
            cx.activate(false);
        }
        self.smoke_step(cx);
        cx.notify();
    }

    fn smoke_step(&mut self, cx: &mut Context<Self>) {
        let Some(sm) = self.smoke.as_mut() else { return };
        if !sm.sent && self.s.ready {
            sm.sent = true;
            let goal = sm.goal.clone();
            println!("SMOKE sending: {goal}");
            self.send(goal, cx);
            return;
        }
        if let Some(req) = self.s.approvals.first().cloned() {
            sm.answered += 1;
            self.answer(true, Some("agent"), req.id, cx);
            return;
        }
        if sm.sent && !sm.touring && self.s.summary.is_some() && !self.s.active {
            sm.touring = true;
            let answered = sm.answered;
            let diffs = self.s.ordered().flat_map(|a| a.items.iter()).filter(|i| matches!(i.kind, crate::state::reducer::ItemKind::Diff { .. })).count();
            println!("SMOKE run done: ok={} approvals={answered} diffs={diffs} tasks={}", self.s.summary.as_ref().is_some_and(|x| x.ok), self.s.tasks.len());
            cx.spawn(async move |this, cx| {
                let pages = [Page::Session, Page::Overview, Page::Tasks, Page::Usage, Page::Files, Page::Models, Page::Settings];
                for dark in [false, true] {
                    for p in pages {
                        let _ = this.update(cx, |this, cx| {
                            theme::apply(dark, None, cx);
                            this.go(p, cx);
                            if p == Page::Files {
                                this.open_file("src/a.ts".into(), cx);
                            }
                        });
                        cx.background_executor().timer(Duration::from_millis(700)).await;
                        println!("SMOKE page {:?} {}", p, if dark { "dark" } else { "light" });
                    }
                }
                let _ = this.update(cx, |this, cx| {
                    this.go(Page::Session, cx);
                    println!("SMOKE OK");
                    cx.quit();
                });
            })
            .detach();
        }
    }

    // --- toasts and output -------------------------------------------------------------------

    pub fn toast(&mut self, tone: Tone, title: impl Into<SharedString>, body: Option<String>, cx: &mut Context<Self>) {
        let id = self.next_toast;
        self.next_toast += 1;
        self.toasts.push(Toast { id, tone, title: title.into(), body: body.map(Into::into) });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
        cx.notify();
        let wait = if tone == Tone::Danger { 7000 } else { 3800 };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(wait)).await;
            let _ = this.update(cx, |this, cx| {
                this.toasts.retain(|t| t.id != id);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn show_output(&mut self, title: impl Into<SharedString>, body: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.output = Some(Output { title: title.into(), body: body.into() });
        cx.notify();
    }

    // --- sending -----------------------------------------------------------------------------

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
            let t = text.clone();
            return self.call(cx, move |api| api.run_command("goal", &format!("note {t}")), |this, r, cx| match r {
                Ok(r) if r.ok => this.toast(Tone::Success, "Note for the goal", Some(r.message), cx),
                Ok(r) => this.toast(Tone::Danger, r.message, None, cx),
                Err(e) => this.toast(Tone::Danger, e.to_string(), None, cx),
            });
        }
        if s.active {
            let focused = self.focus.clone();
            let ids: Vec<String> = match &self.target {
                Target::Broadcast => s.working(),
                Target::Agent(id) => vec![id.clone()],
                Target::Auto => s.steer_target(focused.as_deref()).into_iter().collect(),
            };
            if ids.is_empty() {
                return self.toast(Tone::Warning, "No agent is working right now", None, cx);
            }
            let names: Vec<String> = ids.iter().map(|id| s.agent(id).map(|a| a.cfg.role.clone()).unwrap_or(id.clone())).collect();
            let interrupt = self.interrupt && ids.len() == 1;
            self.interrupt = false;
            return self.call(
                cx,
                move |api| {
                    let mut ok = 0;
                    let mut last_err = None;
                    for id in &ids {
                        let r = if interrupt { api.interrupt_agent(id, &text) } else { api.message_agent(id, &text) };
                        match r {
                            Ok(_) => ok += 1,
                            Err(e) => last_err = Some(e),
                        }
                    }
                    if ok == 0 { Err(last_err.unwrap_or_else(|| anyhow::anyhow!("not delivered"))) } else { Ok(()) }
                },
                move |this, r, cx| match r {
                    Ok(()) if interrupt => this.toast(Tone::Success, format!("Interrupted {}", names.join(", ")), Some("It stops and carries on from your message.".into()), cx),
                    Ok(()) => this.toast(Tone::Success, format!("→ {}", names.join(", ")), Some("They'll read it at their next step.".into()), cx),
                    Err(e) => this.toast(Tone::Danger, e.to_string(), None, cx),
                },
            );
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
            Err(e) => this.toast(Tone::Danger, e.to_string(), None, cx),
        });
    }

    pub fn run_slash(&mut self, text: &str, cx: &mut Context<Self>) {
        let body = text.trim().trim_start_matches('/');
        let (name, args) = match body.split_once(char::is_whitespace) {
            Some((n, a)) => (n.to_lowercase(), a.trim().to_string()),
            None => (body.to_lowercase(), String::new()),
        };
        let go = |this: &mut Self, p: Page, cx: &mut Context<Self>| {
            this.go(p, cx);
        };
        match name.as_str() {
            "quit" | "exit" | "q" => return self.close(cx),
            "settings" | "config" | "status" | "api" | "agents" => return go(self, Page::Settings, cx),
            "usage" | "stats" | "tokens" => return go(self, Page::Usage, cx),
            "tasks" => return go(self, Page::Tasks, cx),
            "dashboard" | "overview" => return go(self, Page::Overview, cx),
            "models" => return go(self, Page::Models, cx),
            "files" => return go(self, Page::Files, cx),
            "theme" => {
                let a = match args.as_str() {
                    "light" => Appearance::Light,
                    "dark" => Appearance::Dark,
                    "system" => Appearance::System,
                    _ => {
                        if tokens(cx).dark { Appearance::Light } else { Appearance::Dark }
                    }
                };
                return self.set_appearance(a, None, cx);
            }
            "help" => return self.show_help(cx),
            "transcript" => {
                self.focus = self.s.agents.contains_key(&args).then_some(args);
                return go(self, Page::Session, cx);
            }
            _ => {}
        }
        if !self.commands.is_empty() && !self.commands.iter().any(|c| c.name == name) {
            return self.toast(Tone::Danger, format!("Unknown command /{name}"), Some("Type /help to see what's available.".into()), cx);
        }
        let (n, a) = (name.clone(), args.clone());
        self.call(cx, move |api| api.run_command(&n, &a), move |this, r, cx| match r {
            Ok(r) => {
                if let Some(view) = r.view.as_deref() {
                    match view {
                        "usage" | "stats" => this.go(Page::Usage, cx),
                        "tasks" => this.go(Page::Tasks, cx),
                        _ => {}
                    }
                }
                let msg = if r.message.trim().is_empty() { r.error.clone().unwrap_or_default() } else { r.message.trim_end().to_string() };
                if msg.is_empty() {
                    if r.view.is_none() {
                        this.toast(Tone::Success, format!("/{name} done"), None, cx);
                    }
                } else if !msg.contains('\n') && msg.len() < 140 {
                    this.toast(if r.ok { Tone::Success } else { Tone::Danger }, msg, None, cx);
                } else {
                    this.show_output(format!("/{name}{}", if args.is_empty() { String::new() } else { format!(" {args}") }), msg, cx);
                }
                if ["model", "auto", "manual", "clear", "resume"].contains(&name.as_str()) {
                    this.refresh_session(cx);
                }
            }
            Err(e) => this.toast(Tone::Danger, format!("/{name} failed"), Some(e.to_string()), cx),
        });
    }

    fn run_shell(&mut self, cmd: String, cx: &mut Context<Self>) {
        let root = self.core.root.clone();
        let c = cmd.clone();
        let task = cx.background_executor().spawn(async move {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
            std::process::Command::new(shell)
                .args(["-lc", &c])
                .current_dir(root)
                .envs(crate::core::process::user_env())
                .stdin(std::process::Stdio::null())
                .output()
        });
        self.toast(Tone::Neutral, format!("$ {cmd}"), None, cx);
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |this, cx| match r {
                Ok(out) => {
                    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
                    text.push_str(&String::from_utf8_lossy(&out.stderr));
                    let code = out.status.code().unwrap_or(-1);
                    let title = if code == 0 { format!("$ {cmd}") } else { format!("$ {cmd}  (exit {code})") };
                    this.show_output(title, if text.trim().is_empty() { "(no output)".to_string() } else { text }, cx);
                }
                Err(e) => this.toast(Tone::Danger, e.to_string(), None, cx),
            });
        })
        .detach();
    }

    fn show_help(&mut self, cx: &mut Context<Self>) {
        let mut lines = vec!["Commands".to_string(), String::new()];
        for (n, d) in LOCAL_COMMANDS {
            lines.push(format!("  /{n:<14} {d}"));
        }
        for c in &self.commands {
            if !LOCAL_COMMANDS.iter().any(|(n, _)| *n == c.name) {
                lines.push(format!("  /{:<14} {}", c.name, c.description));
            }
        }
        lines.extend(["".into(), "Prefixes".into(), "".into(), "  /command       run a command".into(), "  !cmd           run a shell command in the project".into()]);
        lines.extend(["".into(), "Keys".into(), "".into(), "  ⌘1–⌘6          pages, ⌘, settings".into(), "  ⇧⇥             Build / Plan".into(), "  ⌘.             stop the run".into(), "  ⌘L             the composer".into()]);
        self.show_output("Help", lines.join("\n"), cx);
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.call(cx, |api| api.cancel(), |this, r, cx| match r {
            Ok(_) => this.toast(Tone::Neutral, "Stopping after the current step…", None, cx),
            Err(e) => this.toast(Tone::Danger, e.to_string(), None, cx),
        });
    }

    /// `id` names the request on screen, so an answer can't land on another one. A 409 means
    /// another client (the TUI, the phone) answered first.
    pub fn answer(&mut self, ok: bool, scope: Option<&'static str>, id: Option<i64>, cx: &mut Context<Self>) {
        self.s.approvals.retain(|a| a.id != id || id.is_none());
        cx.notify();
        self.call(cx, move |api| api.approve(ok, scope, None, id), |this, r, cx| {
            if let Err(e) = r {
                let m = e.to_string();
                if m.contains("already") || m.contains("409") {
                    this.toast(Tone::Neutral, "That request was already settled", None, cx);
                } else {
                    this.toast(Tone::Danger, m, None, cx);
                }
            }
        });
    }

    /// Approves exactly the requests on screen, never a dangerous one: those are asked precisely
    /// so they're decided on their own.
    pub fn approve_all(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<Option<i64>> = self.s.approvals.iter().filter(|a| !a.dangerous.unwrap_or(false)).map(|a| a.id).collect();
        for id in ids {
            self.answer(true, None, id, cx);
        }
    }

    pub fn deny_with(&mut self, id: Option<i64>, note: String, cx: &mut Context<Self>) {
        self.s.approvals.retain(|a| a.id != id);
        cx.notify();
        self.call(cx, move |api| api.approve(false, None, Some(serde_json::json!({ "reason": note })), id), |this, r, cx| {
            if let Err(e) = r {
                this.toast(Tone::Danger, e.to_string(), None, cx);
            }
        });
    }

    pub fn set_auto(&mut self, on: bool, cx: &mut Context<Self>) {
        self.call(cx, move |api| api.set_auto(on), move |this, r, cx| match r {
            Ok(_) => {
                this.s.auto = on;
                cx.notify();
            }
            Err(e) => this.toast(Tone::Danger, e.to_string(), None, cx),
        });
    }

    pub fn set_setting(&mut self, key: &'static str, on: bool, cx: &mut Context<Self>) {
        self.call(cx, move |api| api.set_settings(serde_json::json!({ key: on })), |this, r, cx| match r {
            Ok(_) => this.refresh_session(cx),
            Err(e) => this.toast(Tone::Danger, e.to_string(), None, cx),
        });
    }

    pub fn set_appearance(&mut self, a: Appearance, window: Option<&mut Window>, cx: &mut Context<Self>) {
        update_prefs(cx, |p| p.appearance = a);
        let dark = theme::resolve_dark(a, window.as_deref());
        theme::apply(dark, window, cx);
        cx.notify();
    }

    pub fn set_reduce_motion(&mut self, on: bool, cx: &mut Context<Self>) {
        update_prefs(cx, |p| p.reduce_motion = on);
        cx.set_global(ReduceMotion(on));
        cx.notify();
    }

    pub fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        match page {
            Page::Usage if self.stats.is_none() => self.call(cx, |api| api.stats(), |this, r, cx| {
                if let Ok(s) = r {
                    this.stats = Some(s);
                    cx.notify();
                }
            }),
            Page::Files if self.files.is_none() => self.call(cx, |api| api.files(), |this, r, cx| {
                this.files = Some(r.unwrap_or_default());
                cx.notify();
            }),
            Page::Models => {
                self.call(cx, |api| api.installed_models(), |this, r, cx| {
                    this.installed = r.ok();
                    cx.notify();
                });
                self.call(cx, |api| api.local_device(), |this, r, cx| {
                    this.device = r.ok();
                    cx.notify();
                });
            }
            Page::Settings => {
                self.call(cx, |api| api.credentials(), |this, r, cx| {
                    this.credentials = r.ok();
                    cx.notify();
                });
                self.call(cx, |api| api.providers(), |this, r, cx| {
                    this.providers = r.ok();
                    cx.notify();
                });
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn open_file(&mut self, path: String, cx: &mut Context<Self>) {
        let p = path.clone();
        self.open_file = Some((path, Ok(String::new())));
        cx.notify();
        self.call(cx, move |api| api.file(&p), move |this, r, cx| {
            if let Some((cur, _)) = &this.open_file {
                let cur = cur.clone();
                this.open_file = Some((cur, r.map_err(|e| e.to_string())));
                cx.notify();
            }
        });
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        let core = self.core.clone();
        cx.background_executor().spawn(async move { core.stop() }).detach();
        let app = self.app.clone();
        cx.defer(move |cx| {
            if let Some(app) = app.upgrade()
                && let Some(window) = cx.windows().first().copied() {
                    let _ = window.update(cx, |_, window, cx| app.update(cx, |a, cx| a.close_project(window, cx)));
                }
        });
    }

    pub fn restart_core(&mut self, cx: &mut Context<Self>) {
        let root = self.core.root.clone();
        let app = self.app.clone();
        self.core.stop();
        cx.defer(move |cx| {
            if let Some(app) = app.upgrade()
                && let Some(window) = cx.windows().first().copied() {
                    let _ = window.update(cx, |_, window, cx| app.update(cx, |a, cx| a.restart(root, window, cx)));
                }
        });
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let core = self.core.clone();
        std::thread::spawn(move || core.stop());
    }
}

pub const LOCAL_COMMANDS: &[(&str, &str)] = &[
    ("tasks", "open the task board"),
    ("tokens", "token usage and cost"),
    ("dashboard", "the whole team at a glance"),
    ("models", "models that run on this Mac"),
    ("files", "the project's files"),
    ("settings", "settings, team and providers"),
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

// --- the shell around the pages ------------------------------------------------------------

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let page: AnyElement = match self.page {
            Page::Session => self.render_session(window, cx).into_any_element(),
            Page::Overview => self.render_overview(cx).into_any_element(),
            Page::Tasks => self.render_tasks(cx).into_any_element(),
            Page::Usage => self.render_usage(cx).into_any_element(),
            Page::Files => self.render_files(cx).into_any_element(),
            Page::Models => self.render_models(cx).into_any_element(),
            Page::Settings => self.render_settings(window, cx).into_any_element(),
        };
        div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .flex()
            .bg(t.ground)
            .on_action(cx.listener(|this, _: &GoSession, _, cx| this.go(Page::Session, cx)))
            .on_action(cx.listener(|this, _: &GoOverview, _, cx| this.go(Page::Overview, cx)))
            .on_action(cx.listener(|this, _: &GoTasks, _, cx| this.go(Page::Tasks, cx)))
            .on_action(cx.listener(|this, _: &GoUsage, _, cx| this.go(Page::Usage, cx)))
            .on_action(cx.listener(|this, _: &GoFiles, _, cx| this.go(Page::Files, cx)))
            .on_action(cx.listener(|this, _: &GoModels, _, cx| this.go(Page::Models, cx)))
            .on_action(cx.listener(|this, _: &GoSettings, _, cx| this.go(Page::Settings, cx)))
            .on_action(cx.listener(|this, _: &StopRun, _, cx| {
                if this.s.active {
                    this.cancel(cx)
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleMode, _, cx| {
                this.mode = if this.mode == Mode::Build { Mode::Plan } else { Mode::Build };
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                let a = if tokens(cx).dark { Appearance::Light } else { Appearance::Dark };
                this.set_appearance(a, Some(window), cx);
            }))
            .on_action(cx.listener(|this, _: &CloseProject, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &FocusComposer, window, cx| {
                this.go(Page::Session, cx);
                this.composer.update(cx, |c, cx| c.focus(window, cx));
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                if let Some(p) = paths.paths().iter().find(|p| p.is_dir()).cloned() {
                    let app = this.app.clone();
                    let _ = app.update(cx, |a, cx| a.open(p, window, cx));
                }
            }))
            .child(drag_strip())
            .child(self.render_rail(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.render_header(cx))
                    .child(div().flex_1().min_h_0().relative().child(page))
                    .child(self.render_status(cx)),
            )
            .child(self.render_toasts(cx))
            .when_some(self.output.as_ref().map(|o| (o.title.clone(), o.body.clone())), |d, (title, body)| d.child(self.render_output(title, body, cx)))
    }
}

impl Workspace {
    /// A rounded strip on the left: the logo, the pages as icons, the current one raised on a tile
    /// that springs between them; settings and the theme at the bottom.
    fn render_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let current = PAGES.iter().position(|(p, ..)| *p == self.page);
        let step = 44.0;
        let mut items = div().relative().flex().flex_col().gap(px(4.));
        if let Some(i) = current {
            items = items.child(
                div()
                    .absolute()
                    .left_0()
                    .size(px(40.))
                    .rounded(px(13.))
                    .bg(t.card)
                    .shadow(t.lift())
                    .with_spring("rail-tile", spring(motion::SNAPPY, px(i as f32 * step), cx), |d, y| d.top(y)),
            );
        }
        for (p, ic, name, key) in PAGES {
            let on = *p == self.page;
            let badge = match p {
                Page::Session if !self.s.approvals.is_empty() => Some(self.s.approvals.len()),
                _ => None,
            };
            let page = *p;
            items = items.child(
                div()
                    .id(SharedString::from(format!("rail-{name}")))
                    .relative()
                    .size(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(13.))
                    .cursor_pointer()
                    .when(!on, |d| d.hover(|s| s.bg(t.hover)))
                    .child(icon(ic, 18., if on { t.ink } else { t.ink_3 }))
                    .when_some(badge, |d, n| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(4.))
                                .right(px(4.))
                                .min_w(px(15.))
                                .h(px(15.))
                                .px(px(3.))
                                .rounded_full()
                                .bg(t.tones.danger.1)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(9.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(hsla(0., 0., 1., 1.))
                                .child(n.to_string()),
                        )
                    })
                    .tooltip({
                        let tip: SharedString = format!("{name}  {key}").into();
                        move |_, cx| cx.new(|_| kit::Tip(tip.clone())).into()
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.go(page, cx))),
            );
        }
        let settings_on = self.page == Page::Settings;
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .w(px(64.))
            .h_full()
            .pt(px(44.))
            .pb(px(14.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(18.))
                    .child(
                        div()
                            .relative()
                            .size(px(32.))
                            .rounded(px(10.))
                            .overflow_hidden()
                            .shadow(t.lift())
                            .child(img("textures/grad-orb.jpg").size_full().rounded(px(10.)).object_fit(ObjectFit::Cover))
                            .child(div().absolute().inset_0().flex().items_center().justify_center().text_size(px(15.)).font_weight(FontWeight::BOLD).text_color(hsla(0., 0., 1., 1.)).child("n")),
                    )
                    .child(div().p(px(4.)).rounded(px(18.)).bg(t.sunken.opacity(0.6)).child(items)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        kit::icon_button("rail-theme", if t.dark { "sun" } else { "moon" })
                            .tooltip("Light or dark  ⇧⌘L")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let a = if tokens(cx).dark { Appearance::Light } else { Appearance::Dark };
                                this.set_appearance(a, Some(window), cx);
                            })),
                    )
                    .child(
                        kit::icon_button("rail-settings", "settings")
                            .selected(settings_on)
                            .tooltip("Settings  ⌘,")
                            .on_click(cx.listener(|this, _, _, cx| this.go(Page::Settings, cx))),
                    ),
            )
    }

    /// Project, goal and run state on the left; context, tokens and cost on the right.
    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let s = &self.s;
        let name = basename(&s.root);
        let (label, tone, ic): (String, Tone, &str) = if !s.online {
            ("Reconnecting".into(), Tone::Warning, "refresh-cw")
        } else if s.active {
            let c = s.task_counts();
            (if c.total > 0 { format!("Running · {}/{}", c.done, c.total) } else { "Running".into() }, Tone::Info, "loader-circle")
        } else if s.summary.as_ref().is_some_and(|x| !x.ok) {
            ("Finished with problems".into(), Tone::Warning, "triangle-alert")
        } else if s.summary.is_some() {
            ("Done".into(), Tone::Success, "circle-check")
        } else {
            ("Ready".into(), Tone::Neutral, "circle-dot")
        };
        let goal = s.goal_status.as_ref().filter(|g| g.live()).map(|g| g.objective.clone()).or_else(|| (!s.goal.is_empty()).then(|| s.goal.clone()));
        let ctx = s.deepest_context().map(|(_, p)| p).unwrap_or(0.0);
        let tokens_total = s.totals.input_tokens + s.totals.output_tokens;
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .h(px(56.))
            .pl(px(8.))
            .pr(px(20.))
            .pt(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .min_w_0()
                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(name))
                    .when_some(goal, |d, g| d.child(icon("chevron-right", 13., t.ink_4)).child(div().min_w_0().max_w(px(460.)).truncate().text_size(px(14.)).text_color(t.ink_2).child(g)))
                    .child(kit::chip(label, tone, Some(ic), &t)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(kit::caption("context", &t))
                            .child(div().w(px(56.)).child(kit::progress("hdr-ctx", ctx as f32, 5., cx)))
                            .child(kit::caption(format!("{}%", ctx.round()), &t)),
                    )
                    .child(div().flex().items_center().gap(px(5.)).child(icon("coins", 13., t.ink_3)).child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(fmt_tokens(tokens_total))))
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(t.ink_2).child(fmt_cost(s.cost, s.cost_known))),
            )
    }

    fn render_status(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let s = &self.s;
        let mut left = div().flex().items_center().gap(px(14.));
        left = left.child(div().flex().items_center().gap(px(6.)).child(div().size(px(6.)).rounded_full().bg(if s.online { t.tones.success.1 } else { t.tones.warning.1 })).child(kit::caption(crate::state::format::short_path(&s.root), &t)));
        if s.auto {
            left = left.child(kit::chip("Auto-approve", Tone::Warning, Some("zap"), &t));
        }
        if s.awake != AwakeState::Off {
            left = left.child(kit::chip("Awake", Tone::Violet, Some("coffee"), &t));
        }
        if let Some(g) = s.goal_status.as_ref().filter(|g| g.live()) {
            left = left.child(kit::chip(format!("Goal · round {}/{}", g.round, g.max_rounds), Tone::Pink, Some("target"), &t));
        }
        if let Some(r) = s.remote.as_ref().filter(|r| r.enabled) {
            let online = r.phones.iter().filter(|p| p.online).count();
            left = left.child(kit::chip(
                if r.link == "up" { format!("Remote · {online} watching") } else { format!("Remote · {}", r.link) },
                if r.link == "up" { Tone::Success } else { Tone::Neutral },
                Some("smartphone"),
                &t,
            ));
        }
        let status = if !s.online && !self.core.alive() { "niti-core stopped".to_string() } else { s.status.clone() };
        div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(32.))
            .px(px(20.))
            .pb(px(4.))
            .child(left)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(kit::caption(status, &t))
                    .when(!s.online && !self.core.alive(), |d| {
                        d.child(kit::button("restart-core", "Restart").small().icon("rotate-ccw").on_click(cx.listener(|this, _, _, cx| this.restart_core(cx))))
                    }),
            )
    }

    fn render_toasts(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let mut col = div().absolute().top(px(16.)).right(px(16.)).flex().flex_col().gap(px(8.)).w(px(340.));
        for toast in &self.toasts {
            let (bg, ink) = t.tone(toast.tone);
            let ic = match toast.tone {
                Tone::Success => "circle-check",
                Tone::Danger => "circle-x",
                Tone::Warning => "triangle-alert",
                _ => "info",
            };
            let id = toast.id;
            col = col.child(
                div()
                    .id(SharedString::from(format!("toast-{id}")))
                    .flex()
                    .gap(px(10.))
                    .p(px(12.))
                    .rounded(px(16.))
                    .bg(t.card)
                    .shadow(t.float())
                    .border_1()
                    .border_color(t.line)
                    .cursor_pointer()
                    .child(div().size(px(26.)).flex_none().rounded(px(8.)).bg(bg).flex().items_center().justify_center().child(icon(ic, 14., ink)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .min_w_0()
                            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(toast.title.clone()))
                            .when_some(toast.body.clone(), |d, b| d.child(kit::caption(b, &t))),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toasts.retain(|x| x.id != id);
                        cx.notify();
                    }))
                    .with_spring(SharedString::from(format!("toast-in-{id}")), spring(motion::BOUNCY, 1.0f32, cx).from(0.0), |d, v| d.opacity(v.clamp(0.0, 1.0)).mt(px((1.0 - v) * -14.0))),
            );
        }
        col
    }

    fn render_output(&self, title: SharedString, body: SharedString, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        div()
            .id("output-scrim")
            .absolute()
            .inset_0()
            .bg(t.scrim)
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.output = None;
                cx.notify();
            }))
            .child(
                kit::card(&t)
                    .id("output-card")
                    .w(px(720.))
                    .max_h(relative(0.8))
                    .flex()
                    .flex_col()
                    .shadow(t.float())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(20.))
                            .py(px(14.))
                            .child(div().font_family(theme::MONO).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(title))
                            .child(kit::icon_button("output-close", "x").on_click(cx.listener(|this, _, _, cx| {
                                this.output = None;
                                cx.notify();
                            }))),
                    )
                    .child(kit::divider(&t))
                    .child(
                        div()
                            .id("output-body")
                            .flex_1()
                            .overflow_y_scroll()
                            .px(px(20.))
                            .py(px(14.))
                            .font_family(theme::MONO)
                            .text_size(px(12.))
                            .text_color(t.ink_2)
                            .whitespace_normal()
                            .children(body.split('\n').map(|l| div().min_h(px(17.)).child(l.to_string())).collect::<Vec<_>>()),
                    )
                    .with_spring("output-in", spring(motion::BOUNCY, 1.0f32, cx).from(0.0), |d, v| d.opacity(v.clamp(0.0, 1.0)).mt(px((1.0 - v) * 30.0))),
            )
    }

    /// True while an agent is working: the composer's stop button and placeholder follow it.
    pub fn running(&self) -> bool {
        self.s.active || self.s.agents.values().any(|a| a.status == AgentStatus::Working)
    }
}

pub fn init_globals(cx: &mut App) {
    let p = super::app::Prefs::load();
    let rm = p.reduce_motion;
    cx.set_global(PrefsGlobal(p));
    cx.set_global(ReduceMotion(rm));
    let _ = prefs;
}
