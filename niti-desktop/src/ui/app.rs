//! The window's root: from choosing a project to a running workspace. Each window holds one
//! project and its own niti-core, as in the Electron app.
//!
//! Launch → (Trust) → Starting → Workspace, with Failed reachable from Starting.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::kit::{self, icon, motion, spring};
use super::theme::{self, Appearance, R_CARD, tokens};
use super::workspace::Workspace;
use crate::core::process::{self, Core, TrustStatus};
use crate::state::format::{basename, fmt_ago, short_path};
use crate::core::types::now_ms;

// --- what the app remembers between launches -------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recent {
    pub root: String,
    pub name: String,
    pub last_opened: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub appearance: Appearance,
    pub reduce_motion: bool,
    pub recents: Vec<Recent>,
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
        // Unwritable support folder: lose the convenience, keep working.
        let _ = std::fs::write(path, serde_json::to_string_pretty(self).unwrap_or_default());
    }
    pub fn note_recent(&mut self, root: &Path) {
        let root_s = root.display().to_string();
        self.recents.retain(|r| r.root != root_s);
        self.recents.insert(0, Recent { name: basename(&root_s), root: root_s, last_opened: now_ms() });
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

// --- the root view -------------------------------------------------------------------------

enum Phase {
    Launch { error: Option<String> },
    Trust { root: PathBuf, status: TrustStatus },
    Starting { root: PathBuf },
    Failed { root: PathBuf, error: String },
    Running(Entity<Workspace>),
}

pub struct AppView {
    phase: Phase,
    _appearance: Option<Subscription>,
}

impl AppView {
    pub fn new(initial: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> AppView {
        // Follow the system appearance while the preference is "System".
        let sub = cx.observe_window_appearance(window, |_, window, cx| {
            if prefs(cx).appearance == Appearance::System {
                theme::apply(theme::resolve_dark(Appearance::System, Some(window)), Some(window), cx);
            }
        });
        let mut v = AppView { phase: Phase::Launch { error: None }, _appearance: Some(sub) };
        if let Some(root) = initial {
            v.open(root, window, cx);
        }
        v
    }

    pub fn pick_folder(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("Open".into()) });
        cx.spawn_in(_window, async move |this, cx| {
            if let Ok(Ok(Some(mut p))) = paths.await
                && let Some(root) = p.pop() {
                    let _ = this.update_in(cx, |this, window, cx| this.open(root, window, cx));
                }
        })
        .detach();
    }

    /// Checks trust, then starts the core. Blocking work runs off the main thread.
    pub fn open(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.phase = Phase::Starting { root: root.clone() };
        cx.notify();
        let r = root.clone();
        let check = cx.background_executor().spawn(async move { process::trust_check(&r) });
        cx.spawn_in(window, async move |this, cx| {
            let res = check.await;
            let _ = this.update_in(cx, |this, window, cx| match res {
                Ok(status) if status.trusted => this.start(root, window, cx),
                Ok(status) => {
                    this.phase = Phase::Trust { root, status };
                    cx.notify();
                }
                Err(e) => {
                    this.phase = Phase::Failed { root, error: e.to_string() };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn grant(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.phase = Phase::Starting { root: root.clone() };
        cx.notify();
        let r = root.clone();
        let task = cx.background_executor().spawn(async move { process::trust_grant(&r) });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            let _ = this.update_in(cx, |this, window, cx| match res {
                Ok(()) => this.start(root, window, cx),
                Err(e) => {
                    this.phase = Phase::Failed { root, error: e.to_string() };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn start(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.phase = Phase::Starting { root: root.clone() };
        cx.notify();
        let core = Core::new(root.clone());
        let c = core.clone();
        let task = cx.background_executor().spawn(async move { c.start() });
        cx.spawn_in(window, async move |this, cx| {
            let res = task.await;
            let _ = this.update_in(cx, |this, window, cx| match res {
                Ok(info) => {
                    cx.update_global::<PrefsGlobal, _>(|p, _| p.0.note_recent(&root));
                    window.set_window_title(&format!("niti — {}", basename(&root.display().to_string())));
                    let view = cx.entity().downgrade();
                    let ws = cx.new(|cx| Workspace::new(core, info, view, window, cx));
                    this.phase = Phase::Running(ws);
                    cx.notify();
                }
                Err(e) => {
                    this.phase = Phase::Failed { root, error: e.to_string() };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Back to the launch screen; the workspace's core stops with it.
    pub fn close_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.phase = Phase::Launch { error: None };
        window.set_window_title("niti");
        cx.notify();
    }

    pub fn restart(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.start(root, window, cx);
    }
}

pub fn core_of(ws: &Entity<Workspace>, cx: &App) -> Arc<Core> {
    ws.read(cx).core.clone()
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let body: AnyElement = match &self.phase {
            Phase::Running(ws) => ws.clone().into_any_element(),
            Phase::Launch { error } => self.launch(error.clone(), window, cx).into_any_element(),
            Phase::Trust { root, status } => self.trust(root.clone(), status.clone(), cx).into_any_element(),
            Phase::Starting { root } => starting(root, cx).into_any_element(),
            Phase::Failed { root, error } => self.failed(root.clone(), error.clone(), cx).into_any_element(),
        };
        div()
            .size_full()
            .bg(t.ground)
            .font_family(theme::FONT)
            .text_color(t.ink)
            .child(body)
    }
}

/// The top strip of a window without a title bar: drags the window, clears the traffic lights.
pub fn drag_strip() -> Div {
    div().absolute().top_0().left_0().w_full().h(px(38.)).on_mouse_down(MouseButton::Left, |e, window, _| {
        if e.click_count == 2 {
            window.titlebar_double_click();
        } else {
            window.start_window_move();
        }
    })
}

impl AppView {
    fn launch(&self, error: Option<String>, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let recents = prefs(cx).recents.clone();
        let now = now_ms();
        let hour = {
            // Local hour without a timezone crate: the shell's `date` is the source of truth on
            // macOS, but the greeting only needs to be roughly right; UTC offset from libc.
            let secs = now / 1000;
            let mut tm: libc::tm = unsafe { std::mem::zeroed() };
            let tt: libc::time_t = secs as libc::time_t;
            // SAFETY: localtime_r writes into our own `tm`.
            unsafe { libc::localtime_r(&tt, &mut tm) };
            tm.tm_hour as u32
        };
        let entity = cx.entity().downgrade();

        let hero = div()
            .relative()
            .w(px(520.))
            .h(px(220.))
            .rounded(px(R_CARD + 6.))
            .overflow_hidden()
            .shadow(t.float())
            .child(img("textures/grad-orb.jpg").absolute().top_0().left_0().size_full().object_fit(ObjectFit::Cover).rounded(px(R_CARD + 6.)))
            .child(kit::gloss(R_CARD + 6.).h(px(70.)))
            .child(
                div()
                    .absolute()
                    .left(px(28.))
                    .bottom(px(24.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(div().text_size(px(13.)).text_color(hsla(0., 0., 1., 0.82)).child(crate::state::format::greeting(hour)))
                    .child(div().text_size(px(34.)).font_weight(FontWeight::BOLD).text_color(hsla(0., 0., 1., 1.)).child("A team of agents,"))
                    .child(div().text_size(px(34.)).font_weight(FontWeight::BOLD).text_color(hsla(0., 0., 1., 0.72)).child("on one project.")),
            )
            .with_spring("hero-in", spring(motion::BOUNCY, 1.0f32, cx).from(0.0), |d, v| d.opacity(v.clamp(0.0, 1.0)).mt(px((1.0 - v) * 24.0)));

        let open_btn = {
            let e = entity.clone();
            kit::button("open", "Open a folder").primary().large().icon("folder-open").on_click(move |_, w, cx| {
                let _ = e.update(cx, |this, cx| this.pick_folder(w, cx));
            })
        };

        let mut list = div().flex().flex_col().gap(px(2.)).w(px(520.));
        if !recents.is_empty() {
            list = list.child(div().px(px(6.)).pb(px(6.)).child(kit::eyebrow("Recent", &t)));
        }
        for (i, r) in recents.iter().take(6).enumerate() {
            let root = PathBuf::from(&r.root);
            let e = entity.clone();
            list = list.child(
                div()
                    .id(SharedString::from(format!("recent-{i}")))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(12.))
                    .py(px(10.))
                    .rounded(px(14.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.card).shadow(t.lift()))
                    .child(div().size(px(34.)).rounded(px(10.)).bg(t.tone(theme::Tone::Violet).0).flex().items_center().justify_center().child(icon("folder-tree", 16., t.tone(theme::Tone::Violet).1)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(r.name.clone()))
                            .child(div().text_size(px(12.)).text_color(t.ink_3).truncate().child(short_path(&r.root))),
                    )
                    .child(kit::caption(fmt_ago(r.last_opened, now), &t))
                    .child(icon("chevron-right", 14., t.ink_4))
                    .on_click(move |_, w, cx| {
                        let root = root.clone();
                        let _ = e.update(cx, |this, cx| this.open(root, w, cx));
                    })
                    .with_spring(SharedString::from(format!("recent-in-{i}")), spring(motion::SMOOTH, 1.0f32, cx).from(-(i as f32) * 0.35), |d, v| {
                        let v = v.clamp(0.0, 1.0);
                        d.opacity(v).ml(px((1.0 - v) * 16.0))
                    }),
            );
        }

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(28.))
            .child(drag_strip())
            .child(hero)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(open_btn)
                    .child(div().flex().items_center().gap(px(6.)).text_size(px(12.)).text_color(t.ink_3).child("or drop a folder on the window")),
            )
            .when_some(error, |d, e| d.child(kit::chip(e, theme::Tone::Danger, Some("circle-alert"), &t)))
            .child(list)
            .child(div().absolute().bottom(px(14.)).child(kit::caption(process::core_label(), &t)))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                if let Some(p) = paths.paths().iter().find(|p| p.is_dir()) {
                    this.open(p.clone(), window, cx);
                }
            }))
    }

    fn trust(&self, root: PathBuf, status: TrustStatus, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let entity = cx.entity().downgrade();
        let (e1, e2) = (entity.clone(), entity);
        let r = root.clone();
        let changed = status.changed;
        div().relative().size_full().flex().items_center().justify_center().child(drag_strip()).child(
            kit::card(&t)
                .w(px(480.))
                .p(px(28.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(div().size(px(48.)).rounded(px(14.)).bg(t.tone(theme::Tone::Warning).0).flex().items_center().justify_center().child(icon("shield-check", 22., t.tone(theme::Tone::Warning).1)))
                .child(kit::title(if changed { "This folder changed" } else { "Trust this folder?" }, &t))
                .child(div().text_size(px(13.5)).text_color(t.ink_2).line_height(relative(1.5)).child(if changed {
                    "niti trusted this folder before, but its agent settings changed since. Agents read files, run commands and follow the project's instructions here."
                } else {
                    "Agents will read files, run commands and follow the project's own instructions in this folder. Only open folders you trust."
                }))
                .child(div().px(px(12.)).py(px(9.)).rounded(px(12.)).bg(t.raised).child(kit::mono(short_path(&root.display().to_string()), &t)))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .pt(px(6.))
                        .child(kit::button("trust-cancel", "Not now").ghost().on_click(move |_, w, cx| {
                            let _ = e1.update(cx, |this, cx| this.close_project(w, cx));
                        }))
                        .child(kit::button("trust-ok", "Trust and open").primary().icon("shield-check").on_click(move |_, w, cx| {
                            let r = r.clone();
                            let _ = e2.update(cx, |this, cx| this.grant(r, w, cx));
                        })),
                )
                .with_spring("trust-in", spring(motion::BOUNCY, 1.0f32, cx).from(0.0), |d, v| d.opacity(v.clamp(0.0, 1.0)).mt(px((1.0 - v) * 20.0))),
        )
    }

    fn failed(&self, root: PathBuf, error: String, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let entity = cx.entity().downgrade();
        let (e1, e2) = (entity.clone(), entity);
        let r = root.clone();
        let log = Core::new(root.clone()).log_tail(20);
        div().relative().size_full().flex().items_center().justify_center().child(drag_strip()).child(
            kit::card(&t)
                .w(px(620.))
                .p(px(28.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(div().size(px(48.)).rounded(px(14.)).bg(t.tone(theme::Tone::Danger).0).flex().items_center().justify_center().child(icon("circle-x", 22., t.tone(theme::Tone::Danger).1)))
                .child(kit::title("niti-core didn't start", &t))
                .child(div().text_size(px(13.5)).text_color(t.ink_2).child(error))
                .when(!log.is_empty(), |d| {
                    d.child(
                        div()
                            .id("core-log")
                            .max_h(px(220.))
                            .overflow_y_scroll()
                            .p(px(12.))
                            .rounded(px(12.))
                            .bg(t.raised)
                            .font_family(theme::MONO)
                            .text_size(px(11.5))
                            .text_color(t.ink_3)
                            .child(log),
                    )
                })
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(kit::button("failed-back", "Choose another folder").ghost().on_click(move |_, w, cx| {
                            let _ = e1.update(cx, |this, cx| this.close_project(w, cx));
                        }))
                        .child(kit::button("failed-retry", "Try again").solid().icon("rotate-ccw").on_click(move |_, w, cx| {
                            let r = r.clone();
                            let _ = e2.update(cx, |this, cx| this.open(r, w, cx));
                        })),
                ),
        )
    }
}

fn starting(root: &Path, cx: &App) -> impl IntoElement {
    let t = tokens(cx).clone();
    div().relative().size_full().flex().flex_col().items_center().justify_center().gap(px(16.)).child(drag_strip()).child(kit::spinner("start-spin", 22., t.ink_3, cx)).child(
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(format!("Opening {}", basename(&root.display().to_string()))))
            .child(kit::caption("Starting niti-core", &t)),
    )
}
