//! One window's journey, as in the Electron app (niti-app/.../store/app.ts): launch → trust →
//! starting → team setup → session, with restarting and error on the side. Each window holds one
//! project and its own niti-core.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::{Sizable as _, WindowExt as _};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::kit::{self, ic, icon};
use super::setup::TeamSetup;
use super::theme::{self, Appearance, MONO, R_LG, tint, tokens};
use super::workspace::Workspace;
use crate::core::api::Api;
use crate::core::process::{self, Core, ServerInfo, TrustStatus};
use crate::core::types::{SessionInfo, now_ms};
use crate::state::format::{basename, fmt_ago, short_path};

// --- what the app remembers between launches -----------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TeamMember {
    pub role: String,
    pub model: String,
    pub lead: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recent {
    pub root: String,
    pub name: String,
    pub last_opened: i64,
    pub team: Vec<TeamMember>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub appearance: Appearance,
    pub accent: theme::Accent,
    pub recents: Vec<Recent>,
    pub sidebar_collapsed: bool,
    pub context_pane: bool,
    pub models: ModelsPrefs,
}

/// The Models page's tab and filters, remembered between launches.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelsPrefs {
    pub tab: String,
    pub sort: String,
    pub tools: bool,
    pub fits: bool,
    pub format: String,
}

impl Default for ModelsPrefs {
    fn default() -> Self {
        ModelsPrefs { tab: "recommended".into(), sort: "downloads".into(), tools: true, fits: false, format: "any".into() }
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { appearance: Appearance::System, accent: theme::Accent::Sky, recents: Vec::new(), sidebar_collapsed: false, context_pane: true, models: ModelsPrefs::default() }
    }
}

fn prefs_path() -> PathBuf {
    // The checks point this at a temp file, so a test run never edits your recents.
    if let Some(p) = std::env::var_os("NITI_DESKTOP_PREFS") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    base.join("Library/Application Support/niti/desktop.json")
}

impl Prefs {
    pub fn load() -> Prefs {
        let mut p: Prefs = std::fs::read_to_string(prefs_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        p.recents.retain(|r| Path::new(&r.root).is_dir());
        p
    }
    pub fn save(&self) {
        let path = prefs_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // An unwritable support folder: lose the convenience, keep working.
        let _ = std::fs::write(path, serde_json::to_string_pretty(self).unwrap_or_default());
    }
    pub fn note_recent(&mut self, root: &Path, team: Option<Vec<TeamMember>>) {
        let root_s = root.display().to_string();
        let prev = self.recents.iter().find(|r| r.root == root_s).cloned();
        self.recents.retain(|r| r.root != root_s);
        let team = team.or(prev.map(|p| p.team)).unwrap_or_default();
        self.recents.insert(0, Recent { name: basename(&root_s), root: root_s, last_opened: now_ms(), team });
        self.recents.truncate(12);
        self.save();
    }
}

pub struct PrefsGlobal(pub Prefs);
impl Global for PrefsGlobal {}

pub fn prefs(cx: &App) -> &Prefs {
    &cx.global::<PrefsGlobal>().0
}

pub fn update_prefs(cx: &mut App, f: impl FnOnce(&mut Prefs)) {
    let p = &mut cx.global_mut::<PrefsGlobal>().0;
    f(p);
    p.save();
}

/// Changes the appearance everywhere and remembers it.
pub fn set_appearance(a: Appearance, window: Option<&mut Window>, cx: &mut App) {
    update_prefs(cx, |p| p.appearance = a);
    let dark = theme::resolve_dark(a, window.as_deref());
    theme::apply(dark, window, cx);
}

/// Changes niti's accent everywhere and remembers it.
pub fn set_accent(a: theme::Accent, window: Option<&mut Window>, cx: &mut App) {
    update_prefs(cx, |p| p.accent = a);
    let dark = tokens(cx).dark;
    theme::apply(dark, window, cx);
}

// --- the root view -------------------------------------------------------------------------

pub enum Phase {
    Launch,
    Trust(TrustStatus),
    Starting { restarting: bool, since: i64 },
    Setup(Entity<TeamSetup>),
    Session(Entity<Workspace>),
    Error(String),
}

pub struct AppView {
    pub phase: Phase,
    pub root: Option<PathBuf>,
    pub core: Option<Arc<Core>>,
    pub info: Option<ServerInfo>,
    dragging: bool,
    focus: FocusHandle,
    _appearance: Subscription,
    /// The size the window was last fitted to; a project grows it once, the welcome shrinks it.
    fitted: Option<Fit>,
}

/// The window's sizes: small for the welcome, trust and error screens, a little larger for team
/// setup, and the full workspace once a project is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Welcome,
    Setup,
    Workspace,
}

impl Fit {
    pub fn size(self) -> ((f64, f64), (f64, f64)) {
        match self {
            Fit::Welcome => ((780., 560.), (640., 460.)),
            Fit::Setup => ((1040., 720.), (880., 600.)),
            Fit::Workspace => ((1360., 880.), (1100., 680.)),
        }
    }
}

actions!(niti_launch, [OpenFolder, TrustOnce, TrustRemember, TrustCancel]);

impl AppView {
    pub fn new(initial: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> AppView {
        // Follow the system appearance while the preference is "System".
        let sub = cx.observe_window_appearance(window, |_, window, cx| {
            if prefs(cx).appearance == Appearance::System {
                theme::apply(theme::resolve_dark(Appearance::System, Some(window)), Some(window), cx);
            }
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut v = AppView { phase: Phase::Launch, root: None, core: None, info: None, dragging: false, focus, _appearance: sub, fitted: Some(Fit::Welcome) };
        if let Some(root) = initial {
            v.open(root, window, cx);
        }
        v
    }

    pub fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Open".into()) });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(mut p))) = paths.await
                && let Some(root) = p.pop() {
                    let _ = this.update_in(cx, |this, window, cx| this.open(root, window, cx));
                }
        })
        .detach();
    }

    /// Checks trust, then starts the core. Blocking work runs off the main thread.
    pub fn open(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.root.is_some() && matches!(self.phase, Phase::Session(_) | Phase::Setup(_)) {
            // This window already has a project: the new one opens beside it.
            open_window(Some(root), cx);
            return;
        }
        self.root = Some(root.clone());
        self.phase = Phase::Starting { restarting: false, since: now_ms() };
        cx.notify();
        let r = root.clone();
        let check = cx.background_executor().spawn(async move { process::trust_check(&r) });
        cx.spawn_in(window, async move |this, cx| {
            let res = check.await;
            let _ = this.update_in(cx, |this, window, cx| match res {
                Ok(status) if status.trusted => this.boot(window, cx),
                // The checks run on a throwaway fixture: trust it once, never remembered.
                Ok(_) if super::harness::Harness::from_env().is_some() => this.boot(window, cx),
                Ok(status) => {
                    this.phase = Phase::Trust(status);
                    window.focus(&this.focus, cx);
                    cx.notify();
                }
                Err(e) => this.fail(e.to_string(), cx),
            });
        })
        .detach();
    }

    fn fail(&mut self, e: String, cx: &mut Context<Self>) {
        self.phase = Phase::Error(e);
        cx.notify();
    }

    /// "Trust once" starts without remembering; the core always runs with NITI_TRUST=1, since the
    /// app has asked.
    pub fn grant(&mut self, remember: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        if !remember {
            return self.boot(window, cx);
        }
        self.phase = Phase::Starting { restarting: false, since: now_ms() };
        cx.notify();
        let task = cx.background_executor().spawn(async move { process::trust_grant(&root) });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            let _ = this.update_in(cx, |this, window, cx| match res {
                Ok(()) => this.boot(window, cx),
                Err(e) => this.fail(e.to_string(), cx),
            });
        })
        .detach();
    }

    /// Starts the core and loads the session, then team setup.
    fn boot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.root.clone() else { return };
        self.phase = Phase::Starting { restarting: false, since: now_ms() };
        cx.notify();
        let core = Core::new(root.clone());
        self.core = Some(core.clone());
        let task = cx.background_executor().spawn(async move {
            let info = core.start()?;
            let api = Api::new(&info.url, &info.token);
            let session = api.session()?;
            anyhow::Ok((info, session))
        });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            let _ = this.update_in(cx, |this, window, cx| match res {
                Ok((info, session)) => {
                    window.set_window_title(&format!("niti — {}", basename(&root.display().to_string())));
                    this.info = Some(info.clone());
                    let api = Api::new(&info.url, &info.token);
                    let app = cx.entity().downgrade();
                    let setup = cx.new(|cx| TeamSetup::new(api, session, root.clone(), app, window, cx));
                    this.phase = Phase::Setup(setup);
                    cx.notify();
                }
                Err(e) => this.fail(e.to_string(), cx),
            });
        })
        .detach();
    }

    /// Settings → Team → Rebuild team: back to the team builder over the running core.
    pub fn rebuild_team(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(info), Some(root)) = (self.info.clone(), self.root.clone()) else { return };
        let api = Api::new(&info.url, &info.token);
        let task = cx.background_executor().spawn({
            let api = api.clone();
            async move { api.session() }
        });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            let _ = this.update_in(cx, |this, window, cx| match res {
                Ok(session) => {
                    let app = cx.entity().downgrade();
                    let setup = cx.new(|cx| TeamSetup::new(api, session, root, app, window, cx));
                    this.phase = Phase::Setup(setup);
                    cx.notify();
                }
                Err(e) => toast(window, cx, ToastKind::Error, e.to_string(), None),
            });
        })
        .detach();
    }

    /// Setup is done. A changed team means a new core: agents.yaml is read only at boot.
    pub fn finish_setup(&mut self, changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(root)) = (self.core.clone(), self.root.clone()) else { return };
        if changed {
            self.phase = Phase::Starting { restarting: true, since: now_ms() };
        }
        cx.notify();
        let known = self.info.clone();
        let task = cx.background_executor().spawn(async move {
            let info = match known {
                Some(i) if !changed => i,
                _ => core.restart()?,
            };
            let session = Api::new(&info.url, &info.token).session()?;
            anyhow::Ok((info, session))
        });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            let _ = this.update_in(cx, |this, window, cx| match res {
                Ok((info, session)) => this.connect(info, session, root, window, cx),
                Err(e) => this.fail(e.to_string(), cx),
            });
        })
        .detach();
    }

    fn connect(&mut self, info: ServerInfo, session: SessionInfo, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(core) = self.core.clone() else { return };
        self.info = Some(info.clone());
        let team: Vec<TeamMember> = session.agents.iter().map(|a| TeamMember { role: a.role.clone(), model: format!("{}/{}", a.provider, a.model), lead: a.is_lead() }).collect();
        cx.update_global::<PrefsGlobal, _>(|p, _| p.0.note_recent(&root, Some(team)));
        let app = cx.entity().downgrade();
        let ws = cx.new(|cx| Workspace::new(core, info, session, app, window, cx));
        self.phase = Phase::Session(ws);
        cx.notify();
    }

    pub fn restart_core(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(core), Some(root)) = (self.core.clone(), self.root.clone()) else { return };
        self.phase = Phase::Starting { restarting: true, since: now_ms() };
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let info = core.restart()?;
            let session = Api::new(&info.url, &info.token).session()?;
            anyhow::Ok((info, session))
        });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            let _ = this.update_in(cx, |this, window, cx| match res {
                Ok((info, session)) => this.connect(info, session, root, window, cx),
                Err(e) => this.fail(e.to_string(), cx),
            });
        })
        .detach();
    }

    /// Back to the launch screen; the core stops with the project.
    pub fn close_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(core) = self.core.take() {
            cx.background_executor().spawn(async move { core.stop() }).detach();
        }
        self.root = None;
        self.info = None;
        self.phase = Phase::Launch;
        window.set_window_title("niti");
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The size this phase wants, or None to stay put: starting keeps the screen it came from,
    /// and rebuilding the team over an open project doesn't shrink the window.
    fn wanted_fit(&self) -> Option<Fit> {
        match &self.phase {
            Phase::Launch | Phase::Trust(_) | Phase::Error(_) => Some(Fit::Welcome),
            Phase::Starting { .. } => None,
            Phase::Setup(_) if self.fitted == Some(Fit::Workspace) => None,
            Phase::Setup(_) => Some(Fit::Setup),
            Phase::Session(_) => Some(Fit::Workspace),
        }
    }

    /// Fits the window to its phase after this frame: AppKit calls back into GPUI as it resizes.
    fn fit_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(want) = self.wanted_fit().filter(|w| Some(*w) != self.fitted) else { return };
        self.fitted = Some(want);
        // The checks size the window themselves.
        if super::harness::Harness::from_env().is_some() {
            return;
        }
        let Some(view) = super::platform::native(window) else { return };
        let (size, min) = want.size();
        cx.spawn_in(window, async move |_, _| super::platform::fit(view, size, min)).detach();
    }

    pub fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.root.clone();
        self.close_project(window, cx);
        if let Some(r) = root {
            self.open(r, window, cx);
        }
    }
}

impl Drop for AppView {
    fn drop(&mut self) {
        if let Some(core) = self.core.take() {
            std::thread::spawn(move || core.stop());
        }
    }
}

/// A new window, optionally straight into a project.
pub fn open_window(root: Option<PathBuf>, cx: &mut App) {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions { title: Some("niti".into()), appears_transparent: true, traffic_light_position: Some(point(px(18.), px(19.))) }),
        // Every window starts at the welcome's size; opening a project grows it (AppView::fit_window).
        window_bounds: Some(WindowBounds::centered(None, size(px(Fit::Welcome.size().0.0 as f32), px(Fit::Welcome.size().0.1 as f32)), cx)),
        window_min_size: Some(size(px(Fit::Welcome.size().1.0 as f32), px(Fit::Welcome.size().1.1 as f32))),
        app_id: Some("app.niti.desktop".into()),
        ..Default::default()
    };
    let _ = cx.open_window(options, move |window, cx| {
        let pref = prefs(cx).appearance;
        theme::apply(theme::resolve_dark(pref, Some(window)), Some(window), cx);
        let view = cx.new(|cx| AppView::new(root.clone(), window, cx));
        cx.new(|cx| gpui_component::Root::new(view, window, cx))
    });
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.fit_window(window, cx);
        let t = tokens(cx).clone();
        let key: &'static str = match &self.phase {
            Phase::Launch => "launch",
            Phase::Trust(_) => "trust",
            Phase::Starting { .. } => "starting",
            Phase::Setup(_) => "setup",
            Phase::Session(_) => "session",
            Phase::Error(_) => "error",
        };
        let screen: AnyElement = match &self.phase {
            Phase::Session(ws) => ws.clone().into_any_element(),
            Phase::Setup(s) => s.clone().into_any_element(),
            Phase::Launch => self.launch(window, cx).into_any_element(),
            Phase::Trust(status) => self.trust(status.clone(), cx).into_any_element(),
            Phase::Starting { restarting, since } => self.starting(*restarting, *since, cx).into_any_element(),
            Phase::Error(e) => self.error(e.clone(), cx).into_any_element(),
        };
        div()
            .id("app")
            .track_focus(&self.focus)
            .key_context(if key == "trust" { "Trust" } else { "Launch" })
            .size_full()
            .bg(t.background)
            .font_family(theme::FONT)
            .text_color(t.foreground)
            .on_action(cx.listener(|this, _: &OpenFolder, window, cx| {
                if matches!(this.phase, Phase::Launch) {
                    this.pick_folder(window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &TrustOnce, window, cx| {
                if matches!(this.phase, Phase::Trust(_)) {
                    this.grant(false, window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &TrustRemember, window, cx| {
                if matches!(this.phase, Phase::Trust(_)) {
                    this.grant(true, window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &TrustCancel, window, cx| {
                if matches!(this.phase, Phase::Trust(_)) {
                    this.close_project(window, cx)
                }
            }))
            .child(kit::fade_in(SharedString::from(format!("screen-{key}")), div().size_full().child(screen), cx))
    }
}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-o", OpenFolder, Some("Launch")),
        KeyBinding::new("1", TrustOnce, Some("Trust")),
        KeyBinding::new("enter", TrustOnce, Some("Trust")),
        KeyBinding::new("2", TrustRemember, Some("Trust")),
        KeyBinding::new("3", TrustCancel, Some("Trust")),
        KeyBinding::new("escape", TrustCancel, Some("Trust")),
    ]);
}

/// The window's top strip on the screens before a project: it drags the window, keeps clear of
/// the traffic lights, and holds a control or two on the right.
pub fn window_chrome(right: Option<AnyElement>) -> Div {
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_end()
        .h(px(52.))
        .pl(px(88.))
        .pr(px(10.))
        .child(drag_area())
        .when_some(right, |d, r| d.child(div().relative().child(r)))
}

/// An invisible area that drags the window (a double click zooms it, as the title bar would).
pub fn drag_area() -> Div {
    div().absolute().top_0().left_0().size_full().on_mouse_down(MouseButton::Left, |e, window, _| {
        if e.click_count == 2 {
            window.titlebar_double_click();
        } else {
            window.start_window_move();
        }
    })
}

/// The theme menu: light, dark or system.
pub fn theme_toggle(id: &str, cx: &App) -> impl IntoElement {
    let t = tokens(cx);
    let pref = prefs(cx).appearance;
    let name = match pref {
        Appearance::System => "monitor",
        _ if t.dark => "moon",
        _ => "sun",
    };
    Button::new(SharedString::from(id.to_string())).ghost().icon(ic(name).size(px(18.))).tooltip("Theme").dropdown_menu(move |menu, _, _| {
        let pick = |a: Appearance| move |_: &ClickEvent, w: &mut Window, cx: &mut App| set_appearance(a, Some(w), cx);
        menu.label("Appearance")
            .separator()
            .item(PopupMenuItem::new("Light").icon(ic("sun")).checked(pref == Appearance::Light).on_click(pick(Appearance::Light)))
            .item(PopupMenuItem::new("Dark").icon(ic("moon")).checked(pref == Appearance::Dark).on_click(pick(Appearance::Dark)))
            .item(PopupMenuItem::new("System").icon(ic("monitor")).checked(pref == Appearance::System).on_click(pick(Appearance::System)))
    })
}

impl AppView {
    fn launch(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let recents = prefs(cx).recents.clone();
        let now = now_ms();
        let entity = cx.entity().downgrade();

        let open = {
            let e = entity.clone();
            // An ink button that presses: it dims and sinks a pixel while held.
            let (ink, ink_fg) = (t.ink, t.ink_fg);
            div()
                .id("open-folder")
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(38.))
                .px(px(16.))
                .rounded(px(10.))
                .bg(ink)
                .text_color(ink_fg)
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(move |s| s.bg(ink.opacity(0.88)))
                .active(move |s| s.bg(ink.opacity(0.74)).mt(px(1.)).mb(px(-1.)))
                .child("Open a folder")
                .child(div().font_family(MONO).text_size(px(11.)).text_color(ink_fg.opacity(0.55)).child("⌘O"))
                .on_click(move |_, w, cx| {
                    let _ = e.update(cx, |this, cx| this.pick_folder(w, cx));
                })
        };
        let open_small = {
            let e = entity.clone();
            Button::new("open-small").ghost().small().icon(ic("folder-plus")).label("Open…").on_click(move |_, w, cx| {
                let _ = e.update(cx, |this, cx| this.pick_folder(w, cx));
            })
        };

        let mut list = div().flex().flex_col().p(px(6.));
        if recents.is_empty() {
            list = list.child(div().py(px(16.)).text_size(px(13.)).text_color(t.muted_fg).child("No projects yet"));
        }
        for (i, r) in recents.iter().enumerate() {
            let root = PathBuf::from(&r.root);
            let (e1, e2, e3) = (entity.clone(), root.clone(), root.clone());
            let mut faces = div().flex().items_center();
            for j in 0..r.team.len().min(6) {
                faces = faces.child(div().ml(px(if j == 0 { 0. } else { -3. })).child(super::kit::avatar(j, 18., false, false, None, cx)));
            }
            let team_tip: SharedString = r.team.iter().map(|m| format!("{} · {}", m.role, m.model)).collect::<Vec<_>>().join("\n").into();
            list = list.child(
                div()
                    .id(SharedString::from(format!("recent-{i}")))
                    .group("recent")
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .pl(px(12.))
                    .pr(px(44.))
                    .py(px(9.))
                    .rounded(px(R_LG))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.muted.opacity(0.6)))
                    .active(|s| s.opacity(0.8))
                    .child(div().flex().flex_col().flex_1().min_w_0().child(div().truncate().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child(r.name.clone())).child(div().truncate().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(short_path(&r.root))))
                    .when(!r.team.is_empty(), |d| d.child(div().id(SharedString::from(format!("team-{i}"))).child(faces).tooltip(kit::tip(team_tip.clone()))))
                    .child(div().w(px(64.)).flex_none().text_right().text_size(px(12.)).text_color(t.muted_fg).child(fmt_ago(r.last_opened, now)))
                    .on_click(move |_, w, cx| {
                        let root = e2.clone();
                        let _ = e1.update(cx, |this, cx| this.open(root, w, cx));
                    })
                    .child(
                        div().absolute().right(px(10.)).top_0().bottom_0().flex().items_center().invisible().group_hover("recent", |s| s.visible()).child(
                            Button::new(SharedString::from(format!("more-{i}"))).ghost().xsmall().icon(ic("more")).dropdown_menu(move |menu, _, _| {
                                let (a, b, c) = (e3.clone(), e3.clone(), e3.clone());
                                menu.item(PopupMenuItem::new("Open in new window").on_click(move |_, _, cx| open_window(Some(a.clone()), cx)))
                                    .item(PopupMenuItem::new("Reveal in Finder").on_click(move |_, _, cx| cx.reveal_path(&b)))
                                    .separator()
                                    .item(PopupMenuItem::new("Remove from recents").icon(ic("trash")).on_click(move |_, _, cx| {
                                        let root = c.display().to_string();
                                        update_prefs(cx, |p| p.recents.retain(|r| r.root != root));
                                        cx.refresh_windows();
                                    }))
                            }),
                        ),
                    ),
            );
        }

        let _ = open_small;
        let recent_card = div().flex().flex_col().child(div().px(px(12.)).pb(px(6.)).text_size(px(12.)).text_color(t.muted_fg).child("Recent")).child(list.p_0());

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.background)
            .child(window_chrome(Some(theme_toggle("launch-theme", cx).into_any_element())))
            .child(
                div().id("launch-scroll").flex_1().overflow_y_scroll().child(
                    div()
                        .mx_auto()
                        .w_full()
                        .max_w(px(560.))
                        .flex()
                        .flex_col()
                        .px(px(32.))
                        .pb(px(40.))
                        .pt(px(48.))
                        .child(kit::wordmark(30., &t))
                        .child(div().mt(px(28.)).flex().items_center().gap(px(14.)).child(open).child(kit::muted("or drop a folder here", 13., &t)))
                        .child(div().mt(px(48.)).ml(px(-12.)).mr(px(-12.)).child(recent_card))
                        .child(div().mt(px(40.)).text_size(px(11.)).text_color(t.muted_fg.opacity(0.6)).child({ let _ = process::core_label; format!("niti desktop {}", env!("CARGO_PKG_VERSION")) })),
                ),
            )
            .when(self.dragging, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset(px(12.))
                        .rounded(px(16.))
                        .border_2()
                        .border_dashed()
                        .border_color(t.primary)
                        .bg(t.background.opacity(0.9))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(12.))
                        .child(icon("folder-open", 40., t.primary))
                        .child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).text_color(t.primary).child("Drop to open this folder")),
                )
            })
            .on_drag_move(cx.listener(|this, _: &DragMoveEvent<ExternalPaths>, _, cx| {
                if !this.dragging {
                    this.dragging = true;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.dragging = false;
                if let Some(p) = paths.paths().iter().find(|p| p.is_dir()).cloned() {
                    this.open(p, window, cx);
                }
                cx.notify();
            }))
    }

    fn trust(&self, status: TrustStatus, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let e = cx.entity().downgrade();
        let (e1, e2, e3) = (e.clone(), e.clone(), e);
        let changed = status.changed;
        let root = self.root.clone().map(|r| r.display().to_string()).unwrap_or_default();
        let bullet = |ic_name: &str, text: &str| div().flex().gap(px(10.)).text_size(px(14.)).text_color(t.muted_fg).child(div().mt(px(2.)).flex_none().child(icon(ic_name, 16., t.muted_fg))).child(div().flex_1().min_w_0().child(text.to_string()));
        let accent = if changed { t.warning } else { t.primary };
        div().size_full().flex().flex_col().child(window_chrome(None)).child(
            div().flex_1().flex().items_center().justify_center().px(px(24.)).pb(px(64.)).child(
                kit::card(&t)
                    .w_full()
                    .max_w(px(512.))
                    .shadow_xl()
                    .flex()
                    .flex_col()
                    .gap(px(20.))
                    .py(px(24.))
                    .child(
                        div()
                            .px(px(24.))
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(div().mb(px(8.)).size(px(44.)).rounded(px(12.)).bg(tint(accent, 13.)).flex().items_center().justify_center().child(icon(if changed { "shield-alert" } else { "shield-check" }, 20., accent)))
                            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(if changed { "This folder's niti config changed" } else { "Do you trust this folder?" }))
                            .child(div().text_size(px(14.)).line_height(relative(1.6)).text_color(t.muted_fg).child(if changed {
                                "Since you last trusted it, .niti/agents.yaml changed. It decides what runs here: MCP servers, language servers, checks and permissions."
                            } else {
                                "niti hasn't run here before. Trusting it lets your agents work in this folder."
                            })),
                    )
                    .child(
                        div()
                            .px(px(24.))
                            .flex()
                            .flex_col()
                            .gap(px(16.))
                            .child(div().flex().items_center().gap(px(10.)).rounded(px(R_LG - 2.)).border_1().border_color(t.border).bg(t.muted.opacity(0.5)).px(px(12.)).py(px(10.)).child(icon("folder-lock", 16., t.muted_fg)).child(div().truncate().font_family(MONO).text_size(px(12.)).child(short_path(&root))))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(10.))
                                    .child(bullet("file-code", "Read and edit files in this folder (writes ask first unless you choose auto-approve)"))
                                    .child(bullet("terminal", "Run shell commands here, inside the OS sandbox where available"))
                                    .child(bullet("plug", "Start the MCP and language servers configured for this project")),
                            ),
                    )
                    .child(
                        div()
                            .px(px(24.))
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(Button::new("trust-cancel").ghost().label("Cancel").child(kit::kbd("esc", &t)).on_click(move |_, w, cx| {
                                let _ = e1.update(cx, |this, cx| this.close_project(w, cx));
                            }))
                            .child(Button::new("trust-once").outline().label("Trust once").child(kit::kbd("1", &t)).on_click(move |_, w, cx| {
                                let _ = e2.update(cx, |this, cx| this.grant(false, w, cx));
                            }))
                            .child(Button::new("trust-remember").primary().label("Trust and remember").child(kit::kbd("2", &t).bg(tint(t.primary_fg, 15.)).text_color(t.primary_fg)).on_click(move |_, w, cx| {
                                let _ = e3.update(cx, |this, cx| this.grant(true, w, cx));
                            })),
                    ),
            ),
        )
    }

    fn starting(&self, restarting: bool, since: i64, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let name = self.root.as_ref().map(|r| basename(&r.display().to_string())).unwrap_or_default();
        let slow = now_ms() - since > 2500;
        if !slow {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(2600)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        div().size_full().flex().flex_col().child(window_chrome(None)).child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(28.))
                .pb(px(80.))
                .child(kit::wordmark(24., &t))
                .child(div().flex().items_center().gap(px(10.)).text_size(px(14.)).text_color(t.muted_fg).child(kit::spinner("start-spin", t.primary, cx)).child(if restarting { "Restarting with your new team…".to_string() } else { format!("Starting niti in {name}…") }))
                .when(slow, |d| d.child(div().max_w(px(384.)).text_center().text_size(px(12.)).text_color(t.muted_fg.opacity(0.8)).child("Connecting MCP servers and indexing the project. The first launch in a folder takes longest."))),
        )
    }

    fn error(&self, error: String, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let e = cx.entity().downgrade();
        let (e1, e2) = (e.clone(), e);
        let log = self.root.as_ref().map(|r| Core::new(r.clone()).log_tail(60)).unwrap_or_default();
        let has_root = self.root.is_some();
        div().size_full().flex().flex_col().child(window_chrome(None)).child(
            div().flex_1().flex().items_center().justify_center().px(px(24.)).pb(px(64.)).child(
                kit::card(&t)
                    .w_full()
                    .max_w(px(672.))
                    .flex()
                    .flex_col()
                    .gap(px(20.))
                    .py(px(24.))
                    .child(
                        div()
                            .px(px(24.))
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(div().mb(px(8.)).size(px(44.)).rounded(px(12.)).bg(tint(t.destructive, 12.)).flex().items_center().justify_center().child(icon("alert", 20., t.destructive)))
                            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child("niti couldn't start here"))
                            .child(div().font_family(MONO).text_size(px(12.)).line_height(relative(1.6)).text_color(t.muted_fg).child(error)),
                    )
                    .when(!log.is_empty(), |d| {
                        d.child(
                            div()
                                .px(px(24.))
                                .child(div().mb(px(8.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child(".niti/core.log"))
                                .child(div().id("core-log").h(px(192.)).overflow_y_scroll().rounded(px(R_LG - 2.)).border_1().border_color(t.border).bg(t.muted.opacity(0.4)).p(px(12.)).font_family(MONO).text_size(px(11.)).line_height(relative(1.6)).text_color(t.muted_fg).child(log)),
                        )
                    })
                    .child(
                        div()
                            .px(px(24.))
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(Button::new("err-close").ghost().icon(ic("folder-open")).label("Choose another folder").on_click(move |_, w, cx| {
                                let _ = e1.update(cx, |this, cx| this.close_project(w, cx));
                            }))
                            .when(has_root, |d| {
                                d.child(Button::new("err-retry").primary().icon(ic("rotate-ccw")).label("Try again").on_click(move |_, w, cx| {
                                    let _ = e2.update(cx, |this, cx| this.retry(w, cx));
                                }))
                            }),
                    ),
            ),
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

/// A toast, sonner-style: what happened, and a line under it.
///
/// The content is laid out here, not by gpui-component's typed notification: that pins its icon 18px
/// from the top whatever the text's line height, so with the app's 14px type the icon sat below the
/// title's line, and its close button floats over the top-right corner, where a long title ran under
/// it. Here the icon is centred on the title's line and the text keeps clear of the close button.
pub fn toast(window: &mut Window, cx: &mut App, kind: ToastKind, title: impl Into<SharedString>, body: Option<String>) {
    use gpui_component::notification::Notification;
    let t = super::theme::tokens(cx).clone();
    let (name, color) = match kind {
        ToastKind::Info => ("info", t.info),
        ToastKind::Success => ("check-circle", t.success),
        ToastKind::Warning => ("triangle-alert", t.warning),
        ToastKind::Error => ("circle-alert", t.destructive),
    };
    let title: SharedString = title.into();
    let n = Notification::new().content(move |_, _, _| {
        div()
            .flex()
            .items_start()
            .gap(px(10.))
            .pr(px(16.)) // the close button's room
            .child(div().h(px(20.)).flex().items_center().child(super::kit::icon(name, 16., color)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(title.clone()))
                    .when_some(body.clone(), |d, b| d.child(div().text_size(px(13.)).line_height(px(18.)).text_color(t.muted_fg).child(b))),
            )
            .into_any_element()
    });
    window.push_notification(n, cx);
}
