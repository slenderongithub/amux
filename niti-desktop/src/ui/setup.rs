//! Team setup on every open (niti-app/.../features/setup/team-setup.tsx, the TUI's picker in
//! tui/internal/wizard/picker.go): keep the team in agents.yaml or build a new one teammate by
//! teammate, pick the lead and the approval mode, save.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::Disableable as _;
use gpui_component::Sizable as _;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use super::app::{AppView, ToastKind, theme_toggle, toast, window_chrome};
use super::command::{CommandList, Item};
use super::kit::{self, ic, icon};
use super::model_parts::{fit_badge, format_badge, model_name, monogram, quant_label, readiness_badge};
use super::theme::{MONO, R_LG, R_XL, tint, tokens};
use crate::core::api::Api;
use crate::core::types::*;
use crate::state::format::{basename, fmt_bytes, fmt_params};

pub const MAX_AGENTS: usize = 6;
// `web`: web_fetch and lookup, plus web_search once a Tavily key is saved — every call still asks.
const DEFAULT_TOOLS: &[&str] = &["read_file", "write_file", "edit", "shell", "web"];

pub const ROLE_SUGGESTIONS: &[(&str, &str)] = &[
    ("Architect", "Plans the structure, keeps the design coherent, and reviews how the pieces fit."),
    ("Backend", "Owns the server, APIs and data layer."),
    ("Frontend", "Owns the UI: components, styling and client-side state."),
    ("Tester", "Writes and runs tests, and reports failures with a clear reproduction."),
    ("Reviewer", "Reviews changes for bugs, missed cases and unclear code before they're accepted."),
    ("DevOps", "Owns builds, CI, scripts and deployment configuration."),
];

pub fn team_hint(n: usize) -> String {
    match n {
        1 => "solo — one model does everything".into(),
        2 => "a lead and a builder".into(),
        n => format!("{n} models working in parallel"),
    }
}

/// Lowercase alphanumerics with single dashes; "agent" when nothing usable is left.
pub fn sanitize(s: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in s.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            dash = false;
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "agent".into() } else { out }
}

pub fn system_prompt(role: &str, desc: &str) -> String {
    let mut p = format!("You are the {role}.");
    if !desc.trim().is_empty() {
        p.push(' ');
        p.push_str(desc.trim());
    }
    format!("{p} Implement your assigned tasks directly and efficiently — you have a limited number of tool calls, so spend them on the task rather than exploring around it. Stay inside the project.")
}

/// The TUI picker's rules for turning a teammate into an AgentConfig, byte-for-byte.
pub fn build_agent(d: &Draft, lead: bool, used: &mut HashSet<String>) -> AgentConfig {
    let mut id = sanitize(&d.role);
    while used.contains(&id) {
        id.push_str("-2");
    }
    used.insert(id.clone());
    AgentConfig {
        id,
        provider: d.provider.clone(),
        model: d.model.clone(),
        role: d.role.clone(),
        system_prompt: system_prompt(&d.role, &d.desc),
        allowed_tools: Some(DEFAULT_TOOLS.iter().map(|s| s.to_string()).collect()),
        lead: lead.then_some(true),
        base_url: d.base_url.clone(),
        ..AgentConfig::default()
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Loading,
    Existing,
    Size,
    Provider(usize),
    Key(usize),
    Model(usize),
    Identity(usize),
    Lead,
    Mode,
    Review,
}

impl Step {
    fn index(&self) -> usize {
        match self {
            Step::Loading | Step::Existing | Step::Size => 0,
            Step::Provider(_) | Step::Key(_) | Step::Model(_) | Step::Identity(_) => 1,
            Step::Lead | Step::Mode => 2,
            Step::Review => 3,
        }
    }
    fn teammate(&self) -> Option<usize> {
        match self {
            Step::Provider(i) | Step::Key(i) | Step::Model(i) | Step::Identity(i) => Some(*i),
            _ => None,
        }
    }
    fn key(&self) -> String {
        format!("{self:?}")
    }
}

#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub provider: String,
    pub model: String,
    pub role: String,
    pub desc: String,
    pub base_url: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Where {
    Cloud,
    Local,
}

#[derive(Default)]
struct Local {
    installed: Option<Vec<InstalledModel>>,
    downloads: Vec<DownloadProgress>,
    recommended: Option<Vec<CatalogModel>>,
    offline: bool,
    device: Option<LocalDevice>,
    found: Vec<FoundModel>,
    adding: Option<String>,
    polling: bool,
}

pub struct TeamSetup {
    api: Api,
    existing: Vec<AgentConfig>,
    root: PathBuf,
    app: WeakEntity<AppView>,
    step: Step,
    history: Vec<Step>,
    dir: f32,
    providers: Option<Providers>,
    creds: HashSet<String>,
    size: usize,
    team: Vec<Draft>,
    lead: usize,
    auto: bool,
    saving: bool,
    where_: Where,
    provider_list: Entity<CommandList>,
    model_list: Entity<CommandList>,
    models_for: Option<String>,
    key_input: Entity<InputState>,
    role_input: Entity<InputState>,
    desc_input: Entity<TextareaState>,
    local: Local,
    fit: Option<TeamFit>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

actions!(niti_setup, [Back]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", Back, Some("Setup"))]);
}

impl TeamSetup {
    pub fn new(api: Api, session: SessionInfo, root: PathBuf, app: WeakEntity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> TeamSetup {
        let me = cx.entity().downgrade();
        let provider_list = cx.new(|cx| {
            let me = me.clone();
            CommandList::new(
                "Filter providers…",
                move |it, w, cx| {
                    let id = it.value.to_string();
                    let _ = me.update(cx, |this, cx| this.pick_provider(id, w, cx));
                },
                window,
                cx,
            )
        });
        let model_list = cx.new(|cx| {
            let me = me.clone();
            CommandList::new(
                "Filter, or type any model id…",
                move |it, w, cx| {
                    let m = it.value.to_string();
                    let _ = me.update(cx, |this, cx| this.pick_model(m, w, cx));
                },
                window,
                cx,
            )
            .with_custom(|q| (!q.is_empty()).then(|| Item::new("Custom", q.to_string(), format!("Use {q}")).icon("sparkles", None).mono()))
        });
        let key_input = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("sk-…"));
        let role_input = cx.new(|cx| InputState::new(window, cx));
        let desc_input = cx.new(|cx| TextareaState::new(window, cx).rows(4).placeholder("Owns the API layer and database migrations. Writes tests for everything it touches."));
        let subs = vec![
            cx.subscribe_in(&key_input, window, |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.save_key(window, cx);
                }
                cx.notify();
            }),
            cx.subscribe_in(&role_input, window, |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.identity_done(window, cx);
                }
                cx.notify();
            }),
            cx.subscribe_in(&desc_input, window, |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { secondary: true, .. }) {
                    this.identity_done(window, cx);
                }
            }),
        ];
        let focus = cx.focus_handle();
        let mut s = TeamSetup {
            api: api.clone(),
            existing: session.agents.clone(),
            root,
            app,
            step: Step::Loading,
            history: Vec::new(),
            dir: 1.0,
            providers: None,
            creds: HashSet::new(),
            size: 2,
            team: Vec::new(),
            lead: 0,
            auto: session.auto,
            saving: false,
            where_: Where::Cloud,
            provider_list,
            model_list,
            models_for: None,
            key_input,
            role_input,
            desc_input,
            local: Local::default(),
            fit: None,
            focus,
            _subs: subs,
        };
        window.focus(&s.focus, cx);
        // The checks keep the existing team on open, as the Electron app's harness does.
        let keep = std::env::var("NITI_DESKTOP_SMOKE").is_ok() || std::env::var("NITI_DESKTOP_TOUR").is_ok_and(|v| !v.contains("setup"));
        let task = cx.background_executor().spawn(async move { Ok::<_, anyhow::Error>((api.providers()?, api.credentials()?)) });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            let _ = this.update_in(cx, |this, window, cx| match res {
                Ok((p, c)) => {
                    this.providers = Some(p);
                    this.creds = c.into_iter().map(|x| x.provider).collect();
                    this.refresh_provider_items(cx);
                    if keep && !this.existing.is_empty() {
                        this.finish(false, window, cx);
                    } else {
                        this.step = if this.existing.is_empty() { Step::Size } else { Step::Existing };
                        cx.notify();
                    }
                }
                Err(e) => toast(window, cx, ToastKind::Error, format!("Couldn't load providers: {e}"), None),
            });
        })
        .detach();
        s.load_local(cx);
        s
    }

    fn finish(&mut self, changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let app = self.app.clone();
        cx.defer_in(window, move |_, window, cx| {
            let _ = app.update(cx, |a, cx| a.finish_setup(changed, window, cx));
        });
    }

    fn go(&mut self, next: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.history.push(self.step.clone());
        self.dir = 1.0;
        self.enter(next, window, cx);
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prev) = self.history.pop() else { return };
        self.dir = -1.0;
        // Stepping back past a teammate's provider removes that teammate (the TUI's rule).
        if let Step::Provider(i) = self.step
            && !matches!(prev, Step::Provider(_)) {
                self.team.truncate(i);
            }
        self.enter(prev, window, cx);
    }

    /// Puts focus and fields where the step needs them.
    fn enter(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.step = step.clone();
        match step {
            Step::Provider(_) => {
                self.refresh_provider_items(cx);
                let cur = self.cur().map(|d| d.provider.clone());
                self.provider_list.update(cx, |l, cx| {
                    l.clear(window, cx);
                    if let Some(p) = cur {
                        l.select_value(&p, cx);
                    }
                    l.focus(window, cx);
                });
            }
            Step::Model(i) => {
                let provider = self.team.get(i).map(|d| d.provider.clone()).unwrap_or_default();
                self.load_models(provider, window, cx);
            }
            Step::Key(i) => {
                let ollama = self.team.get(i).is_some_and(|d| d.provider == "ollama");
                self.key_input.update(cx, |k, cx| {
                    k.set_value("", window, cx);
                    k.set_placeholder(if ollama { "http://localhost:11434/v1" } else { "sk-…" }, window, cx);
                    k.focus(window, cx);
                });
            }
            Step::Identity(i) => {
                let d = self.team.get(i).cloned().unwrap_or_default();
                let fallback = format!("Engineer {}", i + 1);
                self.role_input.update(cx, |r, cx| {
                    r.set_value(d.role.clone(), window, cx);
                    r.set_placeholder(fallback, window, cx);
                    r.focus(window, cx);
                });
                self.desc_input.update(cx, |r, cx| r.set_value(d.desc.clone(), window, cx));
            }
            Step::Review => self.load_fit(cx),
            _ => window.focus(&self.focus, cx),
        }
        cx.notify();
    }

    fn cur(&self) -> Option<&Draft> {
        self.step.teammate().and_then(|i| self.team.get(i))
    }

    fn set_draft(&mut self, i: usize, f: impl FnOnce(&mut Draft)) {
        while self.team.len() <= i {
            self.team.push(Draft::default());
        }
        f(&mut self.team[i]);
    }

    fn label_of(&self, id: &str) -> String {
        if let Some(p) = &self.providers {
            for list in [&p.byok, &p.local, &p.login] {
                if let Some(hit) = list.iter().find(|x| x.id == id) {
                    return hit.label.clone();
                }
            }
        }
        id.to_string()
    }

    fn refresh_provider_items(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.providers.clone() else { return };
        let t = tokens(cx).clone();
        let mut items = Vec::new();
        let cats: [(&str, &Vec<ProviderRow>); 3] = [("API key", &p.byok), ("Local & compatible", &p.local), ("Sign in", &p.login)];
        for (_, list) in &cats {
            for pr in list.iter().filter(|pr| pr.id != "local" && self.creds.contains(&pr.id)) {
                items.push(Item::new("Ready — key saved", pr.id.clone(), pr.label.clone()).detail(pr.id.clone()).icon("check", Some(t.success)).keywords("ready"));
            }
        }
        for (label, list) in &cats {
            for pr in list.iter().filter(|pr| pr.id != "local" && !self.creds.contains(&pr.id)) {
                items.push(Item::new(*label, pr.id.clone(), pr.label.clone()).detail(pr.id.clone()));
            }
        }
        self.provider_list.update(cx, |l, cx| {
            l.set_empty("No provider matches.");
            l.set_items(items, cx)
        });
    }

    fn pick_provider(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.step.teammate() else { return };
        self.set_draft(i, |d| {
            if d.provider != id {
                d.model.clear();
            }
            d.provider = id.clone();
            d.base_url = None;
        });
        let next = if self.creds.contains(&id) { Step::Model(i) } else { Step::Key(i) };
        self.go(next, window, cx);
    }

    fn load_models(&mut self, provider: String, window: &mut Window, cx: &mut Context<Self>) {
        let cur = self.cur().map(|d| d.model.clone()).unwrap_or_default();
        self.model_list.update(cx, |l, cx| {
            l.clear(window, cx);
            l.set_loading(true, cx);
            l.focus(window, cx);
        });
        self.models_for = Some(provider.clone());
        let api = self.api.clone();
        let p = provider.clone();
        let task = cx.background_executor().spawn(async move { api.models(&p) });
        cx.spawn_in(window, async move |this, cx| {
            let models = task.await.unwrap_or_default();
            let _ = this.update_in(cx, |this, _, cx| {
                if this.models_for.as_deref() != Some(&provider) {
                    return;
                }
                let n = models.len();
                let items: Vec<Item> = models.into_iter().map(|m| Item::new(format!("{n} models"), m.clone(), m.clone()).mono().checked(m == cur)).collect();
                this.model_list.update(cx, |l, cx| {
                    l.set_empty(if n == 0 { "This provider lists no models — type one." } else { "Press Enter to use it as typed." });
                    l.set_items(items, cx);
                    l.select_value(&cur, cx);
                });
            });
        })
        .detach();
    }

    fn pick_model(&mut self, m: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.step.teammate() else { return };
        if m.trim().is_empty() {
            return;
        }
        self.set_draft(i, |d| d.model = m.trim().to_string());
        self.go(Step::Identity(i), window, cx);
    }

    fn save_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.step.teammate() else { return };
        let value = self.key_input.read(cx).value().trim().to_string();
        if value.is_empty() || self.saving {
            return;
        }
        let provider = self.team.get(i).map(|d| d.provider.clone()).unwrap_or_default();
        let label = self.label_of(&provider);
        let is_url = value.starts_with("http://") || value.starts_with("https://");
        self.saving = true;
        cx.notify();
        let api = self.api.clone();
        let (p, v) = (provider.clone(), value.clone());
        let task = cx.background_executor().spawn(async move { if is_url { api.save_credential(&p, "local", None, Some(&v)) } else { api.save_credential(&p, "api", Some(&v), None) } });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                match res {
                    Ok(_) => {
                        this.creds.insert(provider.clone());
                        if is_url {
                            this.set_draft(i, |d| d.base_url = Some(value.clone()));
                        }
                        toast(window, cx, ToastKind::Success, format!("{label} {} saved", if is_url { "endpoint" } else { "key" }), None);
                        this.go(Step::Model(i), window, cx);
                    }
                    Err(e) => {
                        toast(window, cx, ToastKind::Error, e.to_string(), None);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn identity_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.step.teammate() else { return };
        let fallback = format!("Engineer {}", i + 1);
        let role = self.role_input.read(cx).value().trim().to_string();
        let desc = self.desc_input.read(cx).value().trim().to_string();
        self.set_draft(i, |d| {
            d.role = if role.is_empty() { fallback } else { role };
            d.desc = desc;
        });
        if i + 1 < self.size {
            self.go(Step::Provider(i + 1), window, cx);
        } else if self.size > 1 {
            self.go(Step::Lead, window, cx);
        } else {
            self.go(Step::Mode, window, cx);
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.saving = true;
        cx.notify();
        let mut used = HashSet::new();
        let lead = if self.size > 1 { self.lead } else { 0 };
        let agents: Vec<AgentConfig> = self.team.iter().take(self.size).enumerate().map(|(i, d)| build_agent(d, i == lead, &mut used)).collect();
        let api = self.api.clone();
        let auto = self.auto;
        let task = cx.background_executor().spawn(async move {
            api.save_agents(&agents)?;
            let auto_err = api.set_auto(auto).err().map(|e| e.to_string());
            anyhow::Ok(auto_err)
        });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            let _ = this.update_in(cx, |this, window, cx| match res {
                Ok(auto_err) => {
                    if let Some(e) = auto_err {
                        toast(window, cx, ToastKind::Warning, format!("Saved the team, but couldn't set the approval mode: {e}"), None);
                    }
                    this.finish(true, window, cx);
                }
                Err(e) => {
                    this.saving = false;
                    toast(window, cx, ToastKind::Error, format!("Couldn't save the team: {e}"), None);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // --- on this Mac ---------------------------------------------------------------------

    fn load_local(&mut self, cx: &mut Context<Self>) {
        let api = self.api.clone();
        let task = cx.background_executor().spawn(async move {
            let installed = api.installed_models().ok();
            let device = api.local_device().ok();
            let found = api.found_models().unwrap_or_default();
            let rec = api.catalog(&CatalogQuery { tab: "recommended".into(), ..CatalogQuery::default() }).ok();
            (installed, device, found, rec)
        });
        cx.spawn(async move |this, cx| {
            let (installed, device, found, rec) = task.await;
            let _ = this.update(cx, |this, cx| {
                let (m, d) = installed.unwrap_or_default();
                this.local.installed = Some(m);
                this.local.downloads = d;
                this.local.device = device;
                this.local.found = found.into_iter().filter(|f| !f.added).collect();
                match rec {
                    Some(r) => {
                        this.local.offline = r.offline.unwrap_or(false);
                        this.local.recommended = Some(r.models.into_iter().take(8).collect());
                    }
                    None => this.local.recommended = Some(Vec::new()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Setup runs before the event stream: a download's progress is polled from the core.
    fn poll_downloads(&mut self, cx: &mut Context<Self>) {
        if self.local.polling {
            return;
        }
        self.local.polling = true;
        let api = self.api.clone();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1200)).await;
            let api2 = api.clone();
            let r = cx.background_executor().spawn(async move { api2.installed_models() }).await;
            let keep = this.update(cx, |this, cx| {
                if let Ok((m, d)) = r {
                    this.local.installed = Some(m);
                    this.local.downloads = d;
                }
                cx.notify();
                let active = this.local.downloads.iter().any(|d| matches!(d.state.as_str(), "downloading" | "queued" | "verifying"));
                if !active {
                    this.local.polling = false;
                }
                active
            });
            if !matches!(keep, Ok(true)) {
                break;
            }
        })
        .detach();
    }

    fn pick_local(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.step.teammate() else { return };
        self.set_draft(i, |d| {
            d.provider = "local".into();
            d.model = id;
            d.base_url = None;
        });
        self.go(Step::Identity(i), window, cx);
    }

    fn load_fit(&mut self, cx: &mut Context<Self>) {
        let local: Vec<String> = self.team.iter().take(self.size).filter(|d| d.provider == "local").map(|d| d.model.clone()).collect();
        if local.is_empty() {
            self.fit = None;
            return;
        }
        let api = self.api.clone();
        let task = cx.background_executor().spawn(async move { api.team_fit(&local).ok() });
        cx.spawn(async move |this, cx| {
            let fit = task.await;
            let _ = this.update(cx, |this, cx| {
                this.fit = fit;
                cx.notify();
            });
        })
        .detach();
    }
}

// --- rendering -----------------------------------------------------------------------------

impl Render for TeamSetup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let step_index = self.step.index();
        let mut steps = div().ml_auto().flex().items_center().gap(px(6.));
        for (i, s) in ["Team", "Teammates", "Rules", "Launch"].iter().enumerate() {
            let (bg, fg) = if i == step_index { (tint(t.primary, 12.), t.primary) } else if i < step_index { (transparent_black(), t.foreground) } else { (transparent_black(), t.muted_fg.opacity(0.6)) };
            steps = steps.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(24.))
                    .px(px(10.))
                    .rounded_full()
                    .bg(bg)
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .child(if i < step_index { icon("check", 12., fg).into_any_element() } else { div().child((i + 1).to_string()).into_any_element() })
                    .child(*s),
            );
        }

        let body = self.render_step(window, cx);
        let key = SharedString::from(format!("step-{}", self.step.key()));
        let dir = self.dir;
        let animated: AnyElement = if kit::reduced(cx) {
            body.into_any_element()
        } else {
            body.with_animation(key, Animation::new(Duration::from_millis(260)).with_easing(ease_out_quint()), move |d, p| d.opacity(p).ml(px((1.0 - p) * 28.0 * dir)).mr(px(-(1.0 - p) * 28.0 * dir))).into_any_element()
        };
        let can_back = !self.history.is_empty() && self.step != Step::Loading;

        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .border_b_1()
                    .border_color(t.border)
                    .px(px(28.))
                    .py(px(16.))
                    .child(kit::wordmark(14., &t))
                    .child(div().text_color(t.muted_fg.opacity(0.5)).child("/"))
                    .child(div().truncate().text_size(px(14.)).text_color(t.muted_fg).child(basename(&self.root.display().to_string())))
                    .child(steps),
            )
            .child(div().relative().flex_1().min_h_0().overflow_hidden().child(div().size_full().flex().flex_col().px(px(28.)).py(px(24.)).child(animated)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_t_1()
                    .border_color(t.border)
                    .px(px(28.))
                    .py(px(12.))
                    .child(Button::new("setup-back").ghost().small().icon(ic("arrow-left")).label("Back").child(kit::kbd("esc", &t)).disabled(!can_back).on_click(cx.listener(|this, _, w, cx| this.back(w, cx))))
                    .child(kit::muted("Enter to choose · arrows to move", 12., &t)),
            );

        div()
            .id("setup")
            .key_context("Setup")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Back, w, cx| this.back(w, cx)))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.background)
            .child(window_chrome(Some(theme_toggle("setup-theme", cx).into_any_element())))
            .child(
                div().flex_1().min_h_0().flex().items_center().justify_center().px(px(24.)).pb(px(40.)).child(
                    kit::card(&t)
                        .w_full()
                        .max_w(px(1024.))
                        .h(px(680.))
                        .max_h(relative(0.95))
                        .flex()
                        .overflow_hidden()
                        .shadow_2xl()
                        .child(main)
                        .child(self.render_preview(cx)),
                ),
            )
    }
}

impl TeamSetup {
    fn step_body(&self, ic_el: AnyElement, title: impl Into<SharedString>, eyebrow: Option<String>, description: impl Into<SharedString>, body: impl IntoElement, t: &super::theme::Tokens) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .mb(px(20.))
                    .flex()
                    .items_start()
                    .gap(px(14.))
                    .child(div().flex_none().size(px(40.)).rounded(px(R_LG)).bg(tint(t.primary, 12.)).flex().items_center().justify_center().child(ic_el))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .when_some(eyebrow, |d, e| d.child(div().mb(px(2.)).text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(t.primary).child(e.to_uppercase())))
                            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
                            .child(div().mt(px(2.)).text_size(px(14.)).text_color(t.muted_fg).child(description.into())),
                    ),
            )
            .child(div().flex().flex_col().flex_1().min_h_0().child(body))
    }

    #[allow(clippy::too_many_arguments)]
    fn option_card(&self, id: impl Into<ElementId>, ic_el: AnyElement, title: impl Into<SharedString>, description: impl Into<SharedString>, selected: bool, kbd: Option<&str>, t: &super::theme::Tokens) -> Stateful<Div> {
        let primary = t.primary;
        div()
            .id(id)
            .group("opt")
            .flex()
            .items_center()
            .gap(px(14.))
            .w_full()
            .p(px(16.))
            .rounded(px(R_XL - 4.))
            .border_1()
            .border_color(if selected { tint(t.primary, 50.) } else { t.border })
            .when(selected, |d| d.bg(tint(t.primary, 6.)))
            .cursor_pointer()
            .hover(|s| s.bg(t.accent.opacity(0.5)))
            .child(div().flex_none().size(px(36.)).rounded(px(R_LG - 2.)).bg(t.muted).flex().items_center().justify_center().child(ic_el))
            .child(div().flex().flex_col().flex_1().min_w_0().child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title.into())).child(div().mt(px(2.)).text_size(px(12.)).line_height(relative(1.5)).text_color(t.muted_fg).child(description.into())))
            .child(match kbd {
                Some(k) => kit::kbd(k.to_string(), t).into_any_element(),
                None => div().invisible().group_hover("opt", |s| s.visible()).child(icon("arrow-right", 16., primary)).into_any_element(),
            })
    }

    fn render_step(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx).clone();
        let size = self.size;
        match self.step.clone() {
            Step::Loading => div().flex_1().flex().items_center().justify_center().child(kit::spinner("setup-load", t.muted_fg, cx)),
            Step::Existing => {
                let n = self.existing.len();
                let desc = self.existing.iter().map(|a| format!("{} · {}/{}", a.role, a.provider, a.model)).collect::<Vec<_>>().join("   ");
                let body = div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(self.option_card("keep", icon("zap", 16., t.muted_fg).into_any_element(), format!("Continue with this team ({n} agent{})", if n == 1 { "" } else { "s" }), desc, true, Some("↵"), &t).on_click(cx.listener(|this, _, w, cx| this.finish(false, w, cx))))
                    .child(self.option_card("new", icon("refresh", 16., t.muted_fg).into_any_element(), "Pick a new team", "Replaces the agents: block in agents.yaml. Everything else in the file is kept.", false, None, &t).on_click(cx.listener(|this, _, w, cx| this.go(Step::Size, w, cx))));
                self.step_body(icon("users", 18., t.primary).into_any_element(), "Your team", None, "This folder already has a team in .niti/agents.yaml.", body, &t)
                    .on_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                        if e.keystroke.key == "enter" {
                            this.finish(false, w, cx);
                        }
                    }))
            }
            Step::Size => {
                let mut grid = div().flex().flex_wrap().gap(px(12.));
                for n in 1..=MAX_AGENTS {
                    let mut faces = div().flex().gap(px(4.));
                    for j in 0..n {
                        faces = faces.child(img(SharedString::from(format!("avatars/niti{}.png", j % 6 + 1))).size(px(16.)));
                    }
                    grid = grid.child(
                        div()
                            .id(("size", n))
                            .w(relative(0.31))
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(px(12.))
                            .p(px(16.))
                            .rounded(px(R_XL - 4.))
                            .border_1()
                            .border_color(if n == size { tint(t.primary, 50.) } else { t.border })
                            .when(n == size, |d| d.bg(tint(t.primary, 6.)))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.accent.opacity(0.5)))
                            .child(faces)
                            .child(div().child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(format!("{n} teammate{}", if n > 1 { "s" } else { "" }))).child(div().text_size(px(12.)).text_color(t.muted_fg).child(team_hint(n))))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.size = n;
                                this.team.truncate(n);
                                this.go(Step::Provider(0), w, cx);
                            })),
                    );
                }
                self.step_body(icon("users", 18., t.primary).into_any_element(), "How many teammates?", None, "Each teammate is one model with its own role. The lead plans the work and hands out tasks.", grid, &t)
            }
            Step::Provider(i) => {
                let local = self.where_ == Where::Local;
                let toggle = kit::segmented(
                    "where",
                    &[("Cloud", Some("cloud")), ("On this Mac", Some("cpu"))],
                    if local { 1 } else { 0 },
                    340.,
                    {
                        let me = cx.entity().downgrade();
                        move |k, w, cx| {
                            let _ = me.update(cx, |this, cx| {
                                this.where_ = if k == 0 { Where::Cloud } else { Where::Local };
                                if this.where_ == Where::Cloud {
                                    this.provider_list.update(cx, |l, cx| l.focus(w, cx));
                                }
                                cx.notify();
                            });
                        }
                    },
                    cx,
                );
                let body = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(12.))
                    .child(toggle)
                    .child(if local { self.render_local(cx).into_any_element() } else { div().flex_1().min_h_0().rounded(px(R_XL - 4.)).border_1().border_color(t.border).overflow_hidden().child(self.provider_list.clone()).into_any_element() });
                self.step_body(
                    icon(if local { "cpu" } else { "cloud" }, 18., t.primary).into_any_element(),
                    if local { "A model on this Mac" } else { "Provider" },
                    Some(format!("Teammate {} of {size}", i + 1)),
                    if local { "Runs privately on this Mac — no key, no cost, works offline. niti loads it when the team starts." } else { "Where this teammate's model runs. Providers with a saved key are ready to go." },
                    body,
                    &t,
                )
            }
            Step::Key(i) => {
                let provider = self.team.get(i).map(|d| d.provider.clone()).unwrap_or_default();
                let label = self.label_of(&provider);
                let has = !self.key_input.read(cx).value().trim().is_empty();
                let body = div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child("API key, or a base URL for a local / compatible server"))
                    .child(div().h(px(44.)).font_family(MONO).child(Input::new(&self.key_input).large()))
                    .child(kit::muted("Anything starting with http:// or https:// is saved as an endpoint instead of a key.", 12., &t))
                    .child(div().mt(px(8.)).child(Button::new("save-key").primary().icon(if self.saving { ic("loader") } else { ic("check") }).label("Save and continue").disabled(!has || self.saving).on_click(cx.listener(|this, _, w, cx| this.save_key(w, cx)))));
                self.step_body(icon("key", 18., t.primary).into_any_element(), format!("{label} key"), Some(format!("Teammate {} of {size}", i + 1)), "Stored in your OS keychain and ~/.config/niti/auth.json — never in the project.", body, &t)
            }
            Step::Model(i) => {
                let provider = self.team.get(i).map(|d| d.provider.clone()).unwrap_or_default();
                let body = div().flex_1().min_h_0().rounded(px(R_XL - 4.)).border_1().border_color(t.border).overflow_hidden().child(self.model_list.clone());
                self.step_body(icon("sparkles", 18., t.primary).into_any_element(), format!("Model · {}", self.label_of(&provider)), Some(format!("Teammate {} of {size}", i + 1)), "Pick from the catalog, or type any model id the provider serves.", body, &t)
            }
            Step::Identity(i) => {
                let role_now = self.role_input.read(cx).value().trim().to_string();
                let fallback = format!("Engineer {}", i + 1);
                let mut sugg = div().flex().flex_wrap().gap(px(6.));
                for (r, d) in ROLE_SUGGESTIONS {
                    let on = role_now == *r;
                    sugg = sugg.child(
                        kit::badge(*r, if on { kit::BadgeKind::Default } else { kit::BadgeKind::Outline }, &t).id(SharedString::from(format!("role-{r}"))).cursor_pointer().on_click(cx.listener(move |this, _, w, cx| {
                            this.role_input.update(cx, |x, cx| x.set_value(r.to_string(), w, cx));
                            if this.desc_input.read(cx).value().is_empty() {
                                this.desc_input.update(cx, |x, cx| x.set_value(d.to_string(), w, cx));
                            }
                            cx.notify();
                        })),
                    );
                }
                let body = div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(div().flex().flex_col().gap(px(8.)).child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child("Role")).child(Input::new(&self.role_input)).child(sugg))
                    .child(div().flex().flex_col().gap(px(8.)).child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(format!("What does {} do?", if role_now.is_empty() { fallback.clone() } else { role_now.clone() }))).child(Textarea::new(&self.desc_input).h(px(96.))))
                    .child(div().child(Button::new("identity-continue").primary().label("Continue").icon(ic("arrow-right")).on_click(cx.listener(|this, _, w, cx| this.identity_done(w, cx)))));
                let avatar_el = kit::avatar(i, 20., false, false, None, cx).into_any_element();
                self.step_body(avatar_el, "Name this teammate", Some(format!("Teammate {} of {size}", i + 1)), "The role is how you and the other agents refer to it; the description goes into its instructions verbatim.", body, &t)
            }
            Step::Lead => {
                let mut col = div().flex().flex_col().gap(px(10.));
                for (i, d) in self.team.iter().take(size).enumerate() {
                    let title = if d.role.is_empty() { format!("Engineer {}", i + 1) } else { d.role.clone() };
                    col = col.child(self.option_card(("lead", i), kit::avatar(i, 28., false, false, None, cx).into_any_element(), title, format!("{} · {}", self.label_of(&d.provider), d.model), i == self.lead, None, &t).on_click(cx.listener(move |this, _, w, cx| {
                        this.lead = i;
                        this.go(Step::Mode, w, cx);
                    })));
                }
                self.step_body(icon("crown", 18., t.primary).into_any_element(), "Who leads?", None, "The lead talks with you, plans the work into tasks, hands them out and integrates the results.", col, &t)
            }
            Step::Mode => {
                let auto = self.auto;
                let body = div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(self.option_card("manual", icon("shield-check", 16., t.muted_fg).into_any_element(), "Manual — ask before each write and shell command", "Quieter than it sounds: ls, git status, cat and friends never ask.", !auto, None, &t).on_click(cx.listener(|this, _, w, cx| {
                        this.auto = false;
                        this.go(Step::Review, w, cx);
                    })))
                    .child(self.option_card("auto", icon("zap", 16., t.muted_fg).into_any_element(), "Auto-approve — don't ask before writes or shell", "Risky commands (rm -rf, force-push) and anything outside the project still confirm.", auto, None, &t).on_click(cx.listener(|this, _, w, cx| {
                        this.auto = true;
                        this.go(Step::Review, w, cx);
                    })));
                self.step_body(icon("shield-check", 18., t.primary).into_any_element(), "Approvals", None, "How much should this team ask before acting? You can change it any time.", body, &t)
            }
            Step::Review => {
                let lead = if size > 1 { self.lead } else { 0 };
                let mut col = div().flex().flex_col().gap(px(8.));
                for (i, d) in self.team.iter().take(size).enumerate() {
                    col = col.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .rounded(px(R_LG - 2.))
                            .border_1()
                            .border_color(t.border)
                            .bg(t.muted.opacity(0.3))
                            .px(px(12.))
                            .py(px(10.))
                            .child(kit::avatar(i, 28., false, i == lead, None, cx))
                            .child(div().flex().flex_col().min_w_0().child(div().truncate().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(if d.role.is_empty() { format!("Engineer {}", i + 1) } else { d.role.clone() })).child(div().truncate().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(format!("{}/{}", d.provider, d.model)))),
                    );
                }
                col = col.when_some(self.local_note(lead, &t), |d, n| d.child(n));
                col = col.child(div().mt(px(4.)).flex().items_center().gap(px(8.)).text_size(px(12.)).text_color(t.muted_fg).child(icon(if self.auto { "zap" } else { "shield-check" }, 14., t.muted_fg)).child(if self.auto { "Auto-approve" } else { "Manual approvals" }));
                let body = div().flex().flex_col().flex_1().child(col).child(div().mt_auto().pt(px(24.)).child(Button::new("launch").primary().large().w_full().icon(if self.saving { ic("loader") } else { ic("rocket") }).label(if self.saving { "Saving…" } else { "Launch team" }).disabled(self.saving).on_click(cx.listener(|this, _, w, cx| this.save(w, cx)))));
                self.step_body(icon("rocket", 18., t.primary).into_any_element(), "Ready to launch", None, "Your team is saved to .niti/agents.yaml and niti restarts with it.", body, &t)
            }
        }
    }

    /// What a team on local models should know before it starts.
    fn local_note(&self, lead: usize, t: &super::theme::Tokens) -> Option<Div> {
        let team: Vec<&Draft> = self.team.iter().take(self.size).collect();
        let local: Vec<String> = team.iter().filter(|d| d.provider == "local").map(|d| d.model.clone()).collect();
        if local.is_empty() {
            return None;
        }
        let installed = self.local.installed.clone().unwrap_or_default();
        let probe_of = |id: &str| installed.iter().find(|m| m.id == id).and_then(|m| m.probe.clone());
        let name = |d: &Draft, i: usize| if d.role.is_empty() { format!("Engineer {}", i + 1) } else { d.role.clone() };
        let mut distinct: Vec<String> = Vec::new();
        for m in &local {
            if !distinct.contains(m) {
                distinct.push(m.clone());
            }
        }
        let mut lines: Vec<(&str, String)> = Vec::new();
        if let Some(fit) = &self.fit
            && !fit.together && distinct.len() > 1 {
                lines.push(("hourglass", format!("{} take turns: together they need {}, and this Mac gives models {}. One runs while the other waits.", distinct.iter().map(|m| model_name(m)).collect::<Vec<_>>().join(" and "), fmt_bytes(fit.need), fmt_bytes(fit.budget))));
            }
        for (i, d) in team.iter().enumerate() {
            if d.provider == "local" && probe_of(&d.model).is_some_and(|p| p.verdict == "chat-only") {
                lines.push(("message", format!("{} runs {}, which is chat only: it answers and reviews, but isn't given work that changes files.", name(d, i), model_name(&d.model))));
            }
        }
        if let Some(ld) = team.get(lead)
            && ld.provider == "local" && probe_of(&ld.model).is_some_and(|p| p.plan_mode == "none") {
                lines.push(("users", format!("{} couldn't split work in niti's check, so a teammate makes the plan.", model_name(&ld.model))));
            }
        let unchecked: Vec<String> = distinct.iter().filter(|id| !installed.is_empty() && probe_of(id).is_none()).map(|m| model_name(m)).collect();
        if !unchecked.is_empty() {
            lines.push(("shield-check", format!("niti checks {} once before the first task (about a minute each).", unchecked.join(" and "))));
        }
        if lines.is_empty() {
            return None;
        }
        let mut col = div().mt(px(4.)).flex().flex_col().gap(px(6.)).rounded(px(R_LG - 2.)).border_1().border_color(t.border).bg(t.muted.opacity(0.4)).px(px(12.)).py(px(10.)).text_size(px(12.)).text_color(t.muted_fg);
        for (ic_name, text) in lines {
            col = col.child(div().flex().gap(px(8.)).child(div().mt(px(1.)).child(icon(ic_name, 14., t.muted_fg))).child(text));
        }
        Some(col)
    }

    fn render_local(&mut self, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx).clone();
        let value = self.cur().filter(|d| d.provider == "local").map(|d| d.model.clone());
        let group = |label: &str, ic_name: &str| div().flex().items_center().gap(px(6.)).px(px(10.)).py(px(6.)).text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child(icon(ic_name, 14., t.muted_fg)).child(label.to_string());
        let mut list = div().flex().flex_col().p(px(6.));

        list = list.child(group("On this Mac", "hard-drive"));
        match &self.local.installed {
            None => list = list.child(div().m(px(4.)).h(px(48.)).rounded(px(R_LG - 2.)).bg(t.muted)),
            Some(m) if m.is_empty() => list = list.child(div().px(px(12.)).py(px(10.)).text_size(px(12.5)).text_color(t.muted_fg).child("Nothing downloaded yet — get one below. It runs privately on this Mac, no key needed.")),
            Some(models) => {
                for (k, m) in models.clone().into_iter().enumerate() {
                    let on = value.as_deref() == Some(&m.id);
                    let id = m.id.clone();
                    let readiness = readiness_badge(SharedString::from(format!("lp-ready-{k}")), m.probe.as_ref(), false, cx);
                    list = list.child(
                        kit::row(SharedString::from(format!("lp-{k}")), &t)
                            .gap(px(12.))
                            .px(px(10.))
                            .py(px(8.))
                            .when(on, |d| d.bg(tint(t.primary, 8.)))
                            .child(monogram(m.repo.split('/').next().unwrap_or("?"), 32., &t))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().flex().items_center().gap(px(6.)).child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(model_name(&m.id))).when(m.format.as_deref() == Some("mlx"), |d| d.child(format_badge(SharedString::from(format!("lp-fmt-{k}")), Some("mlx"), &t))).children(readiness))
                                    .child(div().truncate().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(format!("{} · {} · {}{}", quant_label(&m.quant, &m.repo), fmt_bytes(m.bytes), fmt_params(m.params), if m.path.is_some() { format!(" · {}", m.source.clone().unwrap_or_else(|| "added".into())) } else { String::new() }))),
                            )
                            .when(m.probe.is_none(), |d| d.child(if m.tools.unwrap_or(false) { icon("wrench", 14., t.primary).into_any_element() } else { div().text_size(px(10.5)).text_color(t.warning).child("chat only").into_any_element() }))
                            .when(on, |d| d.child(icon("check", 16., t.primary)))
                            .on_click(cx.listener(move |this, _, w, cx| this.pick_local(id.clone(), w, cx))),
                    );
                }
            }
        }

        if !self.local.found.is_empty() {
            list = list.child(group("Found on this Mac — add without downloading", "folder-open"));
            for (k, f) in self.local.found.clone().into_iter().enumerate() {
                let id = f.id.clone();
                let adding = self.local.adding.clone();
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(10.))
                        .py(px(8.))
                        .child(monogram(f.repo.split('/').next().unwrap_or("?"), 32., &t))
                        .child(div().flex().flex_col().flex_1().min_w_0().child(div().flex().items_center().gap(px(6.)).child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(model_name(&f.id))).child(format_badge(SharedString::from(format!("found-fmt-{k}")), Some(&f.format), &t))).child(div().truncate().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(format!("{} · {} · {}", fmt_bytes(f.bytes), fmt_params(f.params), f.source))))
                        .child(Button::new(SharedString::from(format!("add-{k}"))).outline().xsmall().icon(if adding.as_deref() == Some(&f.id) { ic("loader") } else { ic("add") }).label("Add and use").disabled(adding.is_some()).on_click(cx.listener(move |this, _, w, cx| {
                            this.local.adding = Some(id.clone());
                            cx.notify();
                            let api = this.api.clone();
                            let fid = id.clone();
                            let task = cx.background_executor().spawn(async move { api.add_found_model(&fid) });
                            let fid = id.clone();
                            cx.spawn_in(w, async move |this, cx| {
                                let r = task.await;
                                let _ = this.update_in(cx, |this, w, cx| match r {
                                    Ok(_) => this.pick_local(fid, w, cx),
                                    Err(e) => {
                                        this.local.adding = None;
                                        toast(w, cx, ToastKind::Error, e.to_string(), None);
                                        cx.notify();
                                    }
                                });
                            })
                            .detach();
                        }))),
                );
            }
        }

        list = list.child(group("Recommended for this Mac", "sparkles"));
        let have: HashSet<String> = self.local.installed.clone().unwrap_or_default().into_iter().map(|m| m.id).collect();
        match &self.local.recommended {
            None => list = list.child(div().flex().flex_col().gap(px(6.)).p(px(4.)).child(div().h(px(48.)).rounded(px(R_LG - 2.)).bg(t.muted)).child(div().h(px(48.)).rounded(px(R_LG - 2.)).bg(t.muted))),
            Some(_) if self.local.offline => list = list.child(div().px(px(12.)).py(px(10.)).text_size(px(12.5)).text_color(t.muted_fg).child("Hugging Face is out of reach — connect to the internet to download a model.")),
            Some(rec) => {
                let to_get: Vec<CatalogModel> = rec.iter().filter(|m| m.pick.as_ref().is_some_and(|p| !have.contains(&format!("{}:{}", m.repo, p.quant)))).cloned().collect();
                if to_get.is_empty() {
                    list = list.child(div().px(px(12.)).py(px(10.)).text_size(px(12.5)).text_color(t.muted_fg).child("You have them all. More on the Models page once the team is running."));
                }
                for (k, m) in to_get.into_iter().enumerate() {
                    let Some(pick) = m.pick.clone() else { continue };
                    let id = format!("{}:{}", m.repo, pick.quant);
                    let d = self.local.downloads.iter().find(|x| x.id == id).cloned();
                    let going = d.as_ref().is_some_and(|d| matches!(d.state.as_str(), "downloading" | "queued" | "verifying"));
                    let size = m.quants.iter().find(|q| q.quant == pick.quant).and_then(|q| q.size);
                    let (repo, quant, name) = (m.repo.clone(), pick.quant.clone(), m.name.clone());
                    list = list.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .px(px(10.))
                            .py(px(8.))
                            .child(monogram(&m.author, 32., &t))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().flex().items_center().gap(px(8.)).child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(m.name.clone())).child(fit_badge(SharedString::from(format!("rec-fit-{k}")), &pick.fit, &t)))
                                    .child(if going {
                                        let dl = d.clone().unwrap_or_default();
                                        let pct = if dl.total > 0.0 { dl.received / dl.total * 100.0 } else { 0.0 };
                                        div().mt(px(4.)).flex().items_center().gap(px(8.)).child(div().flex_1().child(kit::bar(SharedString::from(format!("rec-dl-{k}")), pct as f32, 6., t.primary, cx))).child(div().text_size(px(10.5)).text_color(t.muted_fg).child(if dl.total > 0.0 { format!("{}%", pct.round()) } else { "…".into() })).into_any_element()
                                    } else {
                                        div()
                                            .truncate()
                                            .font_family(MONO)
                                            .text_size(px(11.))
                                            .text_color(t.muted_fg)
                                            .child(format!("{} · {} · {} · {}", pick.quant, size.map(fmt_bytes).unwrap_or_else(|| "?".into()), fmt_params(m.params), m.author))
                                            .when_some(d.as_ref().filter(|d| d.state == "error").and_then(|d| d.error.clone()), |el, e| el.child(div().text_color(t.destructive).child(format!(" · {e}"))))
                                            .into_any_element()
                                    }),
                            )
                            .child(if going {
                                kit::spinner(SharedString::from(format!("rec-spin-{k}")), t.muted_fg, cx)
                            } else {
                                Button::new(SharedString::from(format!("get-{k}")))
                                    .outline()
                                    .xsmall()
                                    .icon(ic("download"))
                                    .label("Get")
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        let api = this.api.clone();
                                        let (r, q, n) = (repo.clone(), quant.clone(), name.clone());
                                        let task = cx.background_executor().spawn(async move { api.download(&r, &q) });
                                        cx.spawn_in(w, async move |this, cx| {
                                            let res = task.await;
                                            let _ = this.update_in(cx, |this, w, cx| match res {
                                                Ok(_) => this.poll_downloads(cx),
                                                Err(e) => toast(w, cx, ToastKind::Error, format!("Couldn't download {n}"), Some(e.to_string())),
                                            });
                                        })
                                        .detach();
                                    }))
                                    .into_any_element()
                            }),
                    );
                }
            }
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(12.))
            .when_some(self.local.device.clone(), |d, dev| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .rounded(px(R_LG - 2.))
                        .border_1()
                        .border_color(t.border)
                        .bg(t.muted.opacity(0.4))
                        .px(px(12.))
                        .py(px(8.))
                        .text_size(px(12.))
                        .text_color(t.muted_fg)
                        .child(icon("cpu", 14., t.muted_fg))
                        .child(format!("{} · {} memory, {} for models", dev.device.chip.trim_start_matches("Apple "), fmt_bytes(dev.device.total_memory), fmt_bytes(dev.device.gpu_budget)))
                        .when(!dev.runtime_available, |d| d.child(div().ml_auto().text_color(t.warning).child("runtime missing — reinstall niti"))),
                )
            })
            .child(div().id("local-list").flex_1().min_h_0().overflow_y_scroll().rounded(px(R_XL - 4.)).border_1().border_color(t.border).child(list))
    }

    fn render_preview(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let mut col = div().id("preview").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(8.)).px(px(16.)).pb(px(16.)).pt(px(4.));
        let existing = self.step == Step::Existing;
        let rows: Vec<Option<Draft>> = if existing {
            self.existing.iter().map(|a| Some(Draft { provider: a.provider.clone(), model: a.model.clone(), role: a.role.clone(), ..Draft::default() })).collect()
        } else {
            (0..self.size.max(self.team.len())).map(|i| self.team.get(i).cloned()).collect()
        };
        for (i, d) in rows.into_iter().enumerate() {
            let active = self.step.teammate() == Some(i);
            let is_lead = if existing {
                self.existing.get(i).is_some_and(|a| a.is_lead())
            } else if self.size == 1 {
                i == 0
            } else {
                i == self.lead && matches!(self.step, Step::Mode | Step::Review | Step::Lead)
            };
            let title = match &d {
                Some(x) if !x.role.is_empty() => x.role.clone(),
                Some(_) => format!("Engineer {}", i + 1),
                None => format!("Teammate {}", i + 1),
            };
            let sub = match &d {
                Some(x) => format!("{}{}", x.provider, if x.model.is_empty() { String::new() } else { format!("/{}", x.model) }),
                None => "not picked yet".into(),
            };
            let keyed = d.as_ref().is_some_and(|x| self.creds.contains(&x.provider));
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .rounded(px(R_XL - 4.))
                    .border_1()
                    .when(d.is_none(), |e| e.border_dashed())
                    .border_color(if active { t.primary } else { t.border })
                    .when(d.is_some(), |e| e.bg(t.card))
                    .px(px(12.))
                    .py(px(10.))
                    .child(div().when(d.is_none(), |e| e.opacity(0.5)).child(kit::avatar(i, 28., false, is_lead, None, cx)))
                    .child(div().flex().flex_col().flex_1().min_w_0().child(div().truncate().text_size(px(14.)).font_weight(FontWeight::MEDIUM).when(d.as_ref().is_none_or(|x| x.role.is_empty()), |e| e.text_color(t.muted_fg)).child(title)).child(div().truncate().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(sub)))
                    .when(keyed, |e| e.child(icon("key", 14., t.muted_fg))),
            );
        }
        div()
            .w(px(340.))
            .flex_none()
            .flex()
            .flex_col()
            .min_h_0()
            .border_l_1()
            .border_color(t.border)
            .bg(t.muted.opacity(0.4))
            .child(div().px(px(24.)).pb(px(12.)).pt(px(20.)).child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child("YOUR TEAM")))
            .child(col)
            .child(div().border_t_1().border_color(t.border).px(px(24.)).py(px(16.)).text_size(px(12.)).line_height(relative(1.6)).text_color(t.muted_fg).child("Teammates work in parallel on tasks the lead hands out, message each other, and review each other's work."))
    }
}

#[cfg(test)]
mod tests {
    use super::{Draft, build_agent, sanitize, team_hint};
    use std::collections::HashSet;

    #[test]
    fn team_rules_match_the_tui() {
        assert_eq!(sanitize("Back End!"), "back-end");
        assert_eq!(sanitize("***"), "agent");
        let mut used = HashSet::new();
        let d = Draft { provider: "anthropic".into(), model: "m".into(), role: "Backend".into(), desc: "Owns the API.".into(), base_url: None };
        let a = build_agent(&d, true, &mut used);
        let b = build_agent(&d, false, &mut used);
        assert_eq!(a.id, "backend");
        assert_eq!(b.id, "backend-2");
        assert_eq!(a.lead, Some(true));
        assert!(b.lead.is_none());
        assert!(a.system_prompt.starts_with("You are the Backend. Owns the API. Implement"));
        assert_eq!(team_hint(1), "solo — one model does everything");
    }
}
