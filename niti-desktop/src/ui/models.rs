//! The Models page (niti-app/.../features/models): open models from Hugging Face that run on this
//! Mac, picked for it (Recommended) or the whole catalogue to search (All models), and what is
//! already installed, with a sheet per model for its quantizations, niti's check and its card.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::text::TextView;
use gpui_component::{Disableable as _, Selectable as _, Sizable as _};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use super::app::{ToastKind, prefs, update_prefs};
use super::kit::{self, ic, icon};
use super::model_parts::{capability_badges, download_bar, engine_install_bar, fit_badge, format_badge, is_active, model_name, model_mark, quant_label, readiness_badge};
use super::theme::{MONO, R_LG, R_MD, R_XL, Tokens, tint, tokens};
use super::workspace::{Answer, Confirm, Page, Workspace};
use crate::core::api::Api;
use crate::core::types::{CatalogModel, CatalogQuery, CatalogResult, DownloadProgress, Fit, FoundModel, InstalledModel, LocalDevice, ModelDetail, RuntimeStatus, now_ms};
use crate::state::format::{fmt_ago, fmt_bytes, fmt_count, fmt_params};

const SORTS: &[(&str, &str)] = &[("downloads", "Most downloaded"), ("likes", "Most liked"), ("trendingScore", "Trending"), ("lastModified", "Recently updated")];
const SUGGESTIONS: &[&str] = &["qwen3 coder", "gemma", "llama 3.2", "mistral small", "deepseek", "phi"];

#[derive(Default)]
struct Snapshot {
    downloads: HashMap<String, DownloadProgress>,
    runtime: HashMap<String, RuntimeStatus>,
}

pub struct ModelsView {
    ws: WeakEntity<Workspace>,
    api: Api,
    tab: String,
    search: Entity<InputState>,
    debounced: String,
    typing: u64,
    sort: String,
    tools: bool,
    fits: bool,
    size: String,
    format: String,
    cache: HashMap<CatalogQuery, CatalogResult>,
    result: Option<CatalogResult>,
    shown_key: Option<CatalogQuery>,
    loading: bool,
    error: Option<String>,
    device: Option<LocalDevice>,
    installed: Vec<InstalledModel>,
    installed_loaded: bool,
    seeded: bool,
    found: Option<Vec<FoundModel>>,
    found_busy: Option<String>,
    checking: Option<String>,
    open: Option<String>,
    details: HashMap<String, ModelDetail>,
    detail_err: Option<String>,
    chosen: String,
    epoch: Option<usize>,
    snap: Snapshot,
    grid_w: Rc<Cell<f32>>,
    /// Demo mode's catalogue is showing; fetched results don't replace it.
    demo: bool,
    _sub: Subscription,
}

fn ended(d: &HashMap<String, DownloadProgress>) -> usize {
    d.values().filter(|d| matches!(d.state.as_str(), "done" | "error" | "cancelled")).count()
}

impl ModelsView {
    pub fn new(ws: WeakEntity<Workspace>, api: Api, window: &mut Window, cx: &mut Context<Self>) -> ModelsView {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search models"));
        let sub = cx.subscribe(&search, |m, s, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let q = s.read(cx).value().trim().to_string();
                m.typing += 1;
                let seq = m.typing;
                // One request per pause in typing, not per keystroke.
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(350)).await;
                    let _ = this.update(cx, |m, cx| {
                        if m.typing == seq && m.debounced != q {
                            m.debounced = q;
                            cx.notify();
                        }
                    });
                })
                .detach();
                cx.notify();
            }
        });
        let p = prefs(cx).models.clone();
        ModelsView {
            ws,
            api,
            tab: p.tab,
            search,
            debounced: String::new(),
            typing: 0,
            sort: p.sort,
            tools: p.tools,
            fits: p.fits,
            size: "any".into(),
            format: p.format,
            cache: HashMap::new(),
            result: None,
            shown_key: None,
            loading: true,
            error: None,
            device: None,
            installed: Vec::new(),
            installed_loaded: false,
            seeded: false,
            found: None,
            found_busy: None,
            checking: None,
            open: None,
            details: HashMap::new(),
            detail_err: None,
            chosen: String::new(),
            epoch: None,
            snap: Snapshot::default(),
            grid_w: Rc::new(Cell::new(900.)),
            demo: false,
            _sub: sub,
        }
    }

    fn save_prefs(&self, cx: &mut App) {
        let (tab, sort, tools, fits, format) = (self.tab.clone(), self.sort.clone(), self.tools, self.fits, self.format.clone());
        update_prefs(cx, move |p| {
            p.models.tab = tab;
            p.models.sort = sort;
            p.models.tools = tools;
            p.models.fits = fits;
            p.models.format = format;
        });
    }

    fn query(&self) -> CatalogQuery {
        if self.tab != "all" {
            return CatalogQuery { tab: "recommended".into(), ..Default::default() };
        }
        CatalogQuery { tab: "all".into(), q: self.debounced.clone(), sort: self.sort.clone(), tools: self.tools, fits: self.fits, size: if self.size == "any" { String::new() } else { self.size.clone() }, format: self.format.clone() }
    }

    fn toast(&self, kind: ToastKind, title: impl Into<SharedString>, body: Option<String>, cx: &mut App) {
        let title = title.into();
        let _ = self.ws.update(cx, |w, cx| w.toast(kind, title, body, cx));
    }

    /// Blocking API work off the main thread, then `done` back on it.
    fn run<T: Send + 'static>(&self, cx: &mut Context<Self>, f: impl FnOnce(&Api) -> anyhow::Result<T> + Send + 'static, done: impl FnOnce(&mut Self, anyhow::Result<T>, &mut Context<Self>) + 'static) {
        let api = self.api.clone();
        let task = cx.background_executor().spawn(async move { f(&api) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                done(m, r, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn fetch_catalog(&mut self, key: CatalogQuery, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        let k = key.clone();
        self.run(cx, move |api| api.catalog(&k), move |m, r, _| {
            // A stale answer, or the demo's catalogue is showing (it must not be replaced).
            if m.demo {
                m.loading = false;
                return;
            }
            if m.query() != key {
                return;
            }
            m.loading = false;
            match r {
                Ok(res) => {
                    if res.offline != Some(true) && res.error.is_none() {
                        m.cache.insert(key, res.clone());
                    }
                    m.result = Some(res);
                }
                Err(e) => m.error = Some(e.to_string()),
            }
        });
    }

    fn retry(&mut self, cx: &mut Context<Self>) {
        let k = self.query();
        self.cache.remove(&k);
        self.fetch_catalog(k, cx);
    }

    fn refresh_local(&mut self, cx: &mut Context<Self>) {
        self.run(cx, |api| api.local_device(), |m, r, _| {
            if let Ok(d) = r {
                m.device = Some(d);
            }
        });
        self.run(cx, |api| api.installed_models(), |m, r, cx| {
            m.installed_loaded = true;
            if let Ok((models, downloads)) = r {
                m.installed = models;
                // Downloads started before this window opened aren't in the event stream's replay;
                // seed them once from the core's own list.
                if !m.seeded && !downloads.is_empty() {
                    m.seeded = true;
                    let _ = m.ws.update(cx, |w, cx| {
                        for d in downloads {
                            w.s.downloads.entry(d.id.clone()).or_insert(d);
                        }
                        cx.notify();
                    });
                }
            }
        });
        self.run(cx, |api| api.found_models(), |m, r, _| m.found = Some(r.unwrap_or_default()));
        if let Some(repo) = self.open.clone() {
            self.load_detail(&repo, cx);
        }
    }

    fn load_detail(&mut self, repo: &str, cx: &mut Context<Self>) {
        if self.demo {
            if let Some(m) = self.result.as_ref().and_then(|r| r.models.iter().find(|m| m.repo == repo)).cloned() {
                let readme = format!("# {}\n\n{} is an open-weights model by {}, tuned for tool use and long coding sessions.\n\n## Intended use\n\nAgentic coding: reading a codebase, planning changes, editing files and running tests.\n\n## Quantizations\n\nGGUF files from Q2 to Q8; Q4_K_M is the usual balance of size and quality.", m.name, m.name, m.author);
                self.details.insert(repo.to_string(), ModelDetail { model: m, readme, fits: HashMap::new() });
            }
            return;
        }
        let r2 = repo.to_string();
        self.run(cx, move |api| api.model_detail(&r2), |m, r, _| match r {
            Ok(d) => {
                m.detail_err = None;
                m.details.insert(d.model.repo.clone(), d);
            }
            Err(e) => m.detail_err = Some(e.to_string()),
        });
    }

    fn open_sheet(&mut self, repo: &str, cx: &mut Context<Self>) {
        self.open = Some(repo.to_string());
        self.detail_err = None;
        let pick = self.details.get(repo).map(|d| &d.model).or_else(|| self.result.as_ref().and_then(|r| r.models.iter().find(|m| m.repo == repo))).map(|m| m.pick.as_ref().map(|p| p.quant.clone()).or(m.quants.first().map(|q| q.quant.clone())).unwrap_or_default());
        self.chosen = pick.unwrap_or_default();
        self.load_detail(repo, cx);
        cx.notify();
    }

    fn start(&self, repo: String, quant: String, name: String, cx: &mut Context<Self>) {
        let (r, q) = (repo.clone(), quant.clone());
        self.run(cx, move |api| api.download(&r, &q), move |m, res, cx| match res {
            Ok(_) => m.toast(ToastKind::Success, format!("Downloading {name}"), Some(format!("{quant} — you can keep working; it finishes in the background.")), cx),
            Err(e) => m.toast(ToastKind::Error, format!("Couldn't download {name}"), Some(e.to_string()), cx),
        });
    }

    fn cancel(&self, id: String, cx: &mut Context<Self>) {
        self.run(cx, move |api| api.cancel_download(&id), |m, r, cx| {
            if let Err(e) = r {
                m.toast(ToastKind::Error, e.to_string(), None, cx);
            }
        });
    }

    fn check(&mut self, id: String, cx: &mut Context<Self>) {
        self.checking = Some(id.clone());
        let id2 = id.clone();
        self.run(cx, move |api| api.check_model(&id2), move |m, r, cx| {
            m.checking = None;
            match r {
                Ok(v) => {
                    let verdict = v.get("probe").and_then(|p| p.get("verdict")).and_then(|x| x.as_str()).unwrap_or("");
                    let label = match verdict {
                        "ready" => "Ready for agent work",
                        "partial" => "Partly ready",
                        _ => "Chat only",
                    };
                    let notes: Vec<String> = v.get("probe").and_then(|p| p.get("notes")).and_then(|n| n.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
                    m.toast(ToastKind::Info, format!("{}: {label}", model_name(&id)), Some(notes.join(" · ")), cx);
                    m.refresh_local(cx);
                }
                Err(e) => m.toast(ToastKind::Error, format!("Couldn't check {}", model_name(&id)), Some(e.to_string()), cx),
            }
        });
    }

    fn remove(&self, m: &InstalledModel, cx: &mut Context<Self>) {
        let name = model_name(&m.id);
        let added = m.path.is_some();
        let desc = if added { format!("niti forgets it; its files stay in {} ({}). You can add it again from Found on this Mac.", m.source.clone().unwrap_or("their folder".into()), m.path.clone().unwrap_or_default()) } else { format!("Frees {}. Agents set to this model stop working until you pick another one or download it again.", fmt_bytes(m.bytes)) };
        let id = m.id.clone();
        let me = cx.entity().downgrade();
        let _ = self.ws.update(cx, move |w, cx| {
            w.ask(
                Confirm {
                    title: format!("{} {name}?", if added { "Remove" } else { "Delete" }).into(),
                    description: desc.into(),
                    confirm: if added { "Remove from niti" } else { "Delete" }.into(),
                    alt: None,
                    destructive: true,
                    on_answer: Box::new(move |a, _w, _, cx| {
                        if a != Answer::Confirm {
                            return;
                        }
                        let id = id.clone();
                        let _ = me.update(cx, move |m, cx| {
                            let id2 = id.clone();
                            m.run(cx, move |api| api.delete_model(&id2), move |m, r, cx| match r {
                                Ok(_) => {
                                    m.toast(ToastKind::Success, "Model deleted", Some(id.clone()), cx);
                                    m.details.clear();
                                    m.cache.clear();
                                    m.refresh_local(cx);
                                }
                                Err(e) => m.toast(ToastKind::Error, e.to_string(), None, cx),
                            });
                        });
                    }),
                },
                cx,
            )
        });
    }

    fn add_found(&mut self, id: String, cx: &mut Context<Self>) {
        self.found_busy = Some(id.clone());
        let id2 = id.clone();
        self.run(cx, move |api| api.add_found_model(&id2), move |m, r, cx| {
            m.found_busy = None;
            match r {
                Ok(_) => {
                    m.toast(ToastKind::Success, format!("Added {}", model_name(&id)), Some("Its files stay where they are. Pick it for an agent under On this Mac.".into()), cx);
                    m.refresh_local(cx);
                }
                Err(e) => m.toast(ToastKind::Error, e.to_string(), None, cx),
            }
        });
    }

    fn mlx(&self, install: bool, cx: &mut Context<Self>) {
        self.run(cx, move |api| if install { api.install_mlx() } else { api.remove_mlx() }, |m, r, cx| {
            if let Err(e) = r {
                m.toast(ToastKind::Error, e.to_string(), None, cx);
            }
            m.refresh_local(cx);
        });
    }

    fn set_tab(&mut self, tab: &str, cx: &mut Context<Self>) {
        self.tab = tab.to_string();
        self.save_prefs(cx);
        cx.notify();
    }
}

impl Render for ModelsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        if let Some(ws) = self.ws.upgrade() {
            let w = ws.read(cx);
            self.snap.downloads = w.s.downloads.clone();
            self.snap.runtime = w.s.runtime.clone();
        }
        // Downloads ending, or the MLX engine changing, refetch what is on this Mac.
        let epoch = ended(&self.snap.downloads) + self.snap.runtime.values().filter(|r| r.engine.as_deref() == Some("mlx") && r.state == "installing").count() * 1000 + self.snap.runtime.get("engine:mlx").map(|r| r.state.len()).unwrap_or(0) * 100_000;
        if self.epoch != Some(epoch) {
            self.epoch = Some(epoch);
            self.refresh_local(cx);
        }
        let key = self.query();
        if self.shown_key.as_ref() != Some(&key) {
            self.shown_key = Some(key.clone());
            match self.cache.get(&key) {
                Some(hit) => {
                    self.result = Some(hit.clone());
                    self.loading = false;
                    self.error = None;
                }
                None => self.fetch_catalog(key, cx),
            }
        }

        let downloading = self.snap.downloads.values().any(|d| is_active(Some(d)));
        let installed_bytes: f64 = self.installed.iter().map(|m| m.bytes).sum();
        let tab_idx = match self.tab.as_str() {
            "all" => 1,
            "installed" => 2,
            _ => 0,
        };
        let me = cx.entity().downgrade();
        let inst_label = if self.installed.is_empty() { "Installed".to_string() } else { format!("Installed  {}", self.installed.len()) };
        let tabs = kit::segmented(
            "models-tab",
            &[("Recommended", None), ("All", None), (&inst_label, None)],
            tab_idx,
            0.,
            {
                let me = me.clone();
                move |i, _, cx| {
                    let _ = me.update(cx, |m, cx| m.set_tab(["recommended", "all", "installed"][i], cx));
                }
            },
            cx,
        );

        // Minimal (the owner): the title and this Mac in one quiet line; tabs and filters under it.
        let dev_line = self.device.as_ref().map(|d| {
            let loaded = d.runtime.iter().filter(|r| r.state == "ready" || r.state == "loading").count();
            let mut parts = vec![d.device.chip.trim_start_matches("Apple ").to_string(), format!("{} memory", fmt_bytes(d.device.total_memory)), format!("{} for models", fmt_bytes(d.device.gpu_budget)), format!("{} downloaded", fmt_bytes(installed_bytes))];
            if loaded > 0 {
                parts.push(format!("{loaded} loaded"));
            }
            parts.join("  ·  ")
        });
        let header = div()
            .flex_none()
            .px(px(24.))
            .pt(px(20.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(div().flex().items_baseline().gap(px(16.)).child(div().text_size(px(23.)).line_height(px(30.)).font_weight(FontWeight::MEDIUM).child("Models")).children(dev_line.map(|l| div().ml_auto().text_size(px(12.)).text_color(t.muted_fg).child(l))))
            .child(
                // One line: the tabs, then the catalogue's filters (the window's minimum width is
                // set so this row never wraps).
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(tabs)
                    .when(self.tab == "all", |d| d.child(self.filters(&t, cx)))
                    .when(self.loading && self.tab != "installed" && self.result.as_ref().is_some_and(|r| !r.models.is_empty()), |d| d.child(div().ml_auto().child(kit::spinner("models-loading", t.muted_fg, cx)))),
            );

        let runtime_warn = self.device.as_ref().filter(|d| !d.runtime_available).map(|_| {
            div().flex().items_center().gap(px(8.)).border_b_1().border_color(t.border).bg(tint(t.warning, 8.)).px(px(24.)).py(px(8.)).text_size(px(12.5)).text_color(t.warning).child("The local runtime is missing from this copy of niti. Reinstall niti to run models.")
        });

        let body = self.body(&t, downloading, window, cx);
        let grid_w = self.grid_w.clone();
        let measure = canvas(move |b, _, _| grid_w.set(b.size.width.as_f32()), |_, _, _, _| {}).absolute().inset_0();

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .children(runtime_warn)
            .child(div().id("models-scroll").flex_1().min_h_0().overflow_y_scroll().child(div().w_full().px(px(24.)).pt(px(4.)).pb(px(24.)).child(div().relative().w_full().child(measure).child(body))))
            .children(self.sheet(&t, cx))
    }
}

/// A select: an outline button with a dropdown of options.
fn select(id: &str, width: f32, current: &str, options: &[(&'static str, &'static str)], me: WeakEntity<ModelsView>, apply: fn(&mut ModelsView, &str), t: &Tokens) -> impl IntoElement {
    let label = options.iter().find(|o| o.0 == current).map(|o| o.1).unwrap_or(options[0].1);
    let opts: Vec<(&'static str, &'static str)> = options.to_vec();
    let cur = current.to_string();
    Button::new(SharedString::from(id.to_string())).outline().w(px(width)).label(label).child(div().ml_auto().child(icon("chevron-down", 12., t.muted_fg))).dropdown_menu(move |menu, _, _| {
        let mut m = menu;
        for (v, l) in &opts {
            let me = me.clone();
            let v = *v;
            m = m.item(PopupMenuItem::new(*l).checked(cur == v).on_click(move |_, _, cx| {
                let _ = me.update(cx, |mv, cx| {
                    apply(mv, v);
                    mv.save_prefs(cx);
                    cx.notify();
                });
            }));
        }
        m
    })
}

impl ModelsView {
    fn filters(&self, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let me = cx.entity().downgrade();
        let has_q = !self.search.read(cx).value().is_empty();
        // A narrow window wraps the filters onto a second line rather than cutting them off.
        div()
            .flex()
            .flex_wrap()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .child(
                div().min_w(px(150.)).flex_1().child(
                    Input::new(&self.search).prefix(icon("search", 14., t.muted_fg)).cleanable(false).when(has_q, |i| {
                        i.suffix(Button::new("models-clear").ghost().xsmall().icon(ic("x")).on_click(cx.listener(|m, _, window, cx| m.search.update(cx, |s, cx| s.set_value("", window, cx)))))
                    }),
                ),
            )
            .child(select("models-sort", 150., &self.sort, SORTS, me.clone(), |m, v| m.sort = v.into(), t))
            .child(select("models-format", 116., &self.format, &[("any", "Any format"), ("gguf", "GGUF"), ("mlx", "MLX")], me.clone(), |m, v| m.format = v.into(), t))
            .child(select("models-size", 112., &self.size, &[("any", "Any size"), ("small", "Small · under 8B"), ("medium", "Medium · 8–32B"), ("large", "Large · over 32B")], me.clone(), |m, v| m.size = v.into(), t))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(6.))
                    .child(Button::new("f-tools").outline().label("Tools").selected(self.tools).tooltip("Only models that can use tools").on_click(cx.listener(|m, _, _, cx| {
                        m.tools = !m.tools;
                        m.save_prefs(cx);
                        cx.notify();
                    })))
                    .child(Button::new("f-fits").outline().label("Fits this Mac").selected(self.fits).tooltip("Only models that fit this Mac").on_click(cx.listener(|m, _, _, cx| {
                        m.fits = !m.fits;
                        m.save_prefs(cx);
                        cx.notify();
                    }))),
            )
    }

    fn body(&mut self, t: &Tokens, downloading: bool, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.tab == "installed" {
            if self.installed_loaded && self.installed.is_empty() && !downloading {
                return div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(
                        kit::card(t).py(px(24.)).child(kit::empty_state("hard-drive", "No models in niti yet", Some("Download one from Recommended — they're picked to run well on this Mac and to work as agents — or add one you already have, below.".into()), false, t).child(Button::new("see-rec").primary().small().icon(ic("sparkles")).label("See recommended models").on_click(cx.listener(|m, _, _, cx| m.set_tab("recommended", cx))))),
                    )
                    .children(self.found_card(t, cx))
                    .children(self.mlx_card(t, cx))
                    .into_any_element();
            }
            return self.installed_list(t, cx);
        }
        let empty = |icon_name: &str, title: String, desc: Option<String>, action: Option<AnyElement>| div().py(px(64.)).child(kit::empty_state(icon_name, title, desc.map(Into::into), false, t).children(action)).into_any_element();
        if let Some(e) = self.error.clone() {
            return empty("triangle-alert", "Couldn't load models".into(), Some(e), Some(Button::new("m-retry").outline().small().icon(ic("refresh")).label("Try again").on_click(cx.listener(|m, _, _, cx| m.retry(cx))).into_any_element()));
        }
        if self.result.as_ref().and_then(|r| r.offline) == Some(true) {
            return empty(
                "wifi-off",
                "Hugging Face is out of reach".into(),
                Some("Browsing needs the internet. Models you've already downloaded keep working offline.".into()),
                Some(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(Button::new("m-retry2").outline().small().icon(ic("refresh")).label("Try again").on_click(cx.listener(|m, _, _, cx| m.retry(cx))))
                        .child(Button::new("m-inst").ghost().small().label("Installed models").on_click(cx.listener(|m, _, _, cx| m.set_tab("installed", cx))))
                        .into_any_element(),
                ),
            );
        }
        let models: Vec<CatalogModel> = self.result.as_ref().map(|r| r.models.clone()).unwrap_or_default();
        if self.loading && models.is_empty() {
            let mut g = div().flex().flex_col();
            for i in 0..10 {
                g = g.child(div().id(("sk", i as usize)).h(px(52.)).flex().items_center().gap(px(16.)).px(px(12.)).border_b_1().border_color(t.border).child(div().w(relative(0.3)).h(px(12.)).rounded(px(4.)).bg(t.muted)).child(div().ml_auto().w(px(240.)).h(px(12.)).rounded(px(4.)).bg(t.muted)).with_animation(("skp", i as usize), Animation::new(Duration::from_millis(1400)).repeat(), |d, p| d.opacity(0.55 + 0.45 * (1. - (p * std::f32::consts::TAU).cos()) / 2.)));
            }
            return g.into_any_element();
        }
        if models.is_empty() {
            let filtered = self.tools || self.fits || self.size != "any" || self.format != "any";
            let title = if self.tab == "recommended" { "Nothing fits this Mac comfortably".to_string() } else if !self.debounced.is_empty() { format!("No models match \"{}\"", self.debounced) } else { "No models match these filters".to_string() };
            let mut col = div().flex().flex_col().items_center().gap(px(10.));
            if self.tab != "recommended" {
                col = col.child(div().text_size(px(13.)).text_color(t.muted_fg).child(if filtered || self.size != "any" { "Loosen a filter, or try one of these:" } else { "Try one of these:" }));
                let mut row = div().flex().flex_wrap().justify_center().gap(px(6.));
                for s in SUGGESTIONS {
                    row = row.child(Button::new(SharedString::from(format!("sg-{s}"))).outline().xsmall().label(*s).on_click(cx.listener(move |m, _, window, cx| m.search.update(cx, |st, cx| st.set_value(*s, window, cx)))));
                }
                col = col.child(row);
            }
            let action: Option<AnyElement> = if filtered {
                Some(Button::new("m-clear").ghost().small().label("Clear filters").on_click(cx.listener(|m, _, _, cx| {
                    m.tools = false;
                    m.fits = false;
                    m.size = "any".into();
                    m.format = "any".into();
                    m.save_prefs(cx);
                    cx.notify();
                })).into_any_element())
            } else if self.tab == "recommended" {
                Some(Button::new("m-browse").outline().small().label("Browse all models").on_click(cx.listener(|m, _, _, cx| m.set_tab("all", cx))).into_any_element())
            } else {
                None
            };
            return div().py(px(56.)).child(kit::empty_state("search-x", title, (self.tab == "recommended").then(|| "Browse All models for smaller quantizations that may still fit.".into()), false, t).when(self.tab != "recommended", |d| d.child(col)).children(action)).into_any_element();
        }
        let head = div().flex().items_center().gap(px(16.)).h(px(34.)).px(px(12.)).border_b_1().border_color(t.border).text_size(px(11.5)).text_color(t.muted_fg).child(div().flex_1().child("Model")).child(div().w(px(64.)).text_right().child("Size")).child(div().w(px(64.)).text_right().child("Context")).child(div().w(px(76.)).text_right().child("Downloads")).child(div().w(px(84.)).child("Fit")).child(div().w(px(150.)).child("File")).child(div().w(px(112.)));
        let mut list = div().flex().flex_col().child(head);
        for (i, m) in models.iter().enumerate() {
            list = list.child(self.card(m, i, t, cx));
        }
        list.into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn download_action(&self, key: &str, installed: bool, d: Option<&DownloadProgress>, disabled: bool, reason: &str, size: Option<f64>, start: impl Fn(&mut Self, &mut Context<Self>) + 'static, cancel: impl Fn(&mut Self, &mut Context<Self>) + 'static, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        if installed {
            return div().flex().items_center().h(px(22.)).px(px(8.)).rounded(px(5.)).bg(tint(t.success, 14.)).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(t.success).child("Installed").into_any_element();
        }
        if let Some(d) = d.filter(|d| is_active(Some(d))) {
            return div().flex().items_center().gap(px(8.)).min_w(px(180.)).child(div().flex_1().child(download_bar(key, d, false, cx))).child(Button::new(SharedString::from(format!("{key}-cancel"))).ghost().xsmall().icon(ic("x")).tooltip("Cancel").on_click(cx.listener(move |m, _, _, cx| cancel(m, cx)))).into_any_element();
        }
        // The page's one action: ink, with the download arrow, the size beside the word.
        let retry = d.is_some_and(|d| d.state == "error");
        let mut b = Button::new(SharedString::from(format!("{key}-dl"))).primary().icon(ic(if retry { "rotate-ccw" } else { "download" })).label(if retry { "Retry" } else { "Download" }).disabled(disabled).on_click(cx.listener(move |m, _, _, cx| start(m, cx)));
        b = if size.is_some() { b.small() } else { b.xsmall() };
        if let Some(s) = size {
            b = b.child(div().ml(px(4.)).opacity(0.75).child(fmt_bytes(s)));
        }
        if disabled && !reason.is_empty() {
            b = b.tooltip(reason.to_string());
        }
        b.into_any_element()
    }

    fn card(&self, m: &CatalogModel, index: usize, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let pick = m.pick.clone();
        let quant = pick.as_ref().and_then(|p| m.quants.iter().find(|q| q.quant == p.quant)).cloned();
        let id = pick.as_ref().map(|p| format!("{}:{}", m.repo, p.quant));
        let download = id.as_ref().and_then(|i| self.snap.downloads.get(i));
        let installed = pick.as_ref().is_some_and(|p| m.installed.contains(&p.quant));
        let wont_fit = pick.as_ref().is_some_and(|p| p.fit.tier == "wont-fit");
        let now = now_ms();
        let stat = |ic_name: &str, label: &str, value: String, wide: bool| div().id(SharedString::from(format!("{}-{label}", m.repo))).flex().min_w_0().items_center().gap(px(6.)).when(wide, |d| d.col_span(2)).tooltip(kit::tip(label.to_string())).child(icon(ic_name, 14., t.muted_fg.opacity(0.7))).child(div().truncate().child(value));
        let repo = m.repo.clone();
        let footer: AnyElement = match (&pick, &quant) {
            (Some(p), Some(q)) => {
                let (r1, q1, n1) = (m.repo.clone(), p.quant.clone(), m.name.clone());
                let cid = id.clone().unwrap_or_default();
                let _ = q;
                div()
                    .flex()
                    .child(self.download_action(&m.repo, installed, download, wont_fit || m.gated, if m.gated { "Gated by its authors — pick another upload of this model." } else { "Needs more memory than this Mac has." }, None, move |mv, cx| mv.start(r1.clone(), q1.clone(), n1.clone(), cx), move |mv, cx| mv.cancel(cid.clone(), cx), t, cx))
                    .into_any_element()
            }
            _ => div().text_size(px(12.)).text_color(t.muted_fg).child("Open").into_any_element(),
        };
        let _ = stat;
        let hover = t.muted.opacity(0.5);
        let fit = pick.as_ref().map(|p| p.fit.clone());
        let file = match (&pick, &quant) {
            (Some(p), Some(q)) => format!("{}{}", quant_label(&p.quant, &m.repo), q.size.map(|s| format!(" · {}", fmt_bytes(s))).unwrap_or_default()),
            _ => "—".into(),
        };
        let _ = now;
        div()
            .id(SharedString::from(format!("card-{}", m.repo)))
            .flex()
            .items_center()
            .gap(px(16.))
            .h(px(52.))
            .px(px(12.))
            .border_b_1()
            .border_color(t.border)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(cx.listener(move |mv, _, _, cx| mv.open_sheet(&repo, cx)))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(10.))
                    .child(model_mark(&m.repo, 24., t))
                    .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(m.name.clone()))
                    .child(div().min_w_0().flex_shrink(4.).truncate().text_size(px(12.)).text_color(t.muted_fg).child(m.author.clone()))
                    .when(!m.tools, |d| d.child(div().flex_none().text_size(px(11.)).text_color(t.muted_fg).child("chat only"))),
            )
            .child(div().w(px(64.)).text_right().font_family(MONO).text_size(px(12.)).child(fmt_params(m.params)))
            .child(div().w(px(64.)).text_right().font_family(MONO).text_size(px(12.)).text_color(t.muted_fg).child(m.context_length.map(|c| format!("{}k", (c / 1024.).round())).unwrap_or("—".into())))
            .child(div().w(px(76.)).text_right().font_family(MONO).text_size(px(12.)).text_color(t.muted_fg).child(fmt_count(m.downloads)))
            .child(div().w(px(84.)).flex().children(fit.map(|f| fit_badge(SharedString::from(format!("{}-fit", m.repo)), &f, t))))
            .child(div().w(px(150.)).truncate().font_family(MONO).text_size(px(11.5)).text_color(t.muted_fg).child(file))
            .child(div().id(SharedString::from(format!("{}-foot", m.repo))).w(px(112.)).flex().justify_end().on_click(|_, _, cx| cx.stop_propagation()).child(footer))
            .with_animation(SharedString::from(format!("card-in-{}", m.repo)), Animation::new(Duration::from_millis(200 + index.min(14) as u64 * 18)).with_easing(ease_out_quint()), move |d, p| {
                let k = index.min(14) as f32 * 18. / (200. + index.min(14) as f32 * 18.);
                d.opacity(((p - k) / (1. - k)).clamp(0., 1.))
            })
            .into_any_element()
    }

    fn installed_list(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let active: Vec<DownloadProgress> = self.snap.downloads.values().filter(|d| is_active(Some(d))).cloned().collect();
        let total: f64 = self.installed.iter().map(|m| m.bytes).sum();
        let now = now_ms();
        let mut col = div().flex().flex_col().gap(px(16.));
        if !active.is_empty() {
            let mut rows = div().flex().flex_col().gap(px(12.)).px(px(16.)).pb(px(16.));
            for d in &active {
                let id = d.id.clone();
                rows = rows.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(model_mark(&d.repo, 32., t))
                        .child(div().flex_1().min_w_0().child(div().mb(px(4.)).flex().gap(px(6.)).items_baseline().child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(model_name(&d.id))).child(div().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(d.quant.clone()))).child(download_bar(&d.id, d, false, cx)))
                        .child(Button::new(SharedString::from(format!("dlc-{}", d.id))).ghost().xsmall().icon(ic("x")).tooltip("Cancel").on_click(cx.listener(move |m, _, _, cx| m.cancel(id.clone(), cx)))),
                );
            }
            col = col.child(kit::card(t).flex().flex_col().gap(px(12.)).child(div().px(px(16.)).pt(px(16.)).child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("Downloading")).child(div().text_size(px(12.)).text_color(t.muted_fg).child("Resumes where it stopped if niti quits."))).child(rows));
        }
        let mut list = div().flex().flex_col();
        for (i, m) in self.installed.iter().enumerate() {
            let r = self.snap.runtime.get(&m.id);
            let loaded = r.is_some_and(|r| r.state == "ready" || r.state == "loading");
            let repo = m.repo.clone();
            let (cid, uid) = (m.id.clone(), m.id.clone());
            let mm = m.clone();
            let row = div()
                .id(SharedString::from(format!("inst-{}", m.id)))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .when(i > 0, |d| d.border_t_1().border_color(t.border))
                .hover(|s| s.bg(t.accent.opacity(0.4)))
                .child(model_mark(&m.repo, 36., t))
                .child(
                    div()
                        .id(SharedString::from(format!("inst-open-{}", m.id)))
                        .flex_1()
                        .min_w_0()
                        .cursor_pointer()
                        .on_click(cx.listener(move |mv, _, _, cx| mv.open_sheet(&repo, cx)))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(div().truncate().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child(model_name(&m.id)))
                                .child(div().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(quant_label(&m.quant, &m.repo)))
                                .when(m.format.as_deref() == Some("mlx"), |d| d.child(format_badge(SharedString::from(format!("if-{}", m.id)), Some("mlx"), t)))
                                .children(readiness_badge(SharedString::from(format!("ir-{}", m.id)), m.probe.as_ref(), self.checking.as_deref() == Some(&m.id) || r.is_some_and(|r| r.state == "checking"), cx))
                                .when_some(m.path.clone(), |d, path| d.child(div().id(SharedString::from(format!("ip-{}", m.id))).flex().items_center().gap(px(4.)).h(px(20.)).px(px(6.)).rounded(px(6.)).border_1().border_color(t.border).text_size(px(10.5)).text_color(t.muted_fg).child(icon("folder-open", 12., t.muted_fg)).child(m.source.clone().unwrap_or("added".into())).tooltip(kit::tip(format!("Used where it is: {path}")))))
                                .when(r.is_some_and(|r| r.state == "waiting"), |d| {
                                    let wf = r.and_then(|r| r.waiting_for.clone()).unwrap_or_default().iter().map(|x| model_name(x)).collect::<Vec<_>>().join(", ");
                                    d.child(div().id(SharedString::from(format!("iw-{}", m.id))).flex().items_center().gap(px(4.)).h(px(20.)).px(px(6.)).rounded(px(6.)).border_1().border_color(t.border).text_size(px(10.5)).text_color(t.muted_fg).child(icon("hourglass", 12., t.muted_fg)).child("Waiting for memory").tooltip(kit::tip(format!("It doesn't fit beside {wf}; it loads as soon as that is idle. The models take turns."))))
                                })
                                .when(loaded, |d| {
                                    let label = if r.is_some_and(|r| r.state == "loading") { "Loading".to_string() } else { format!("Loaded · {}k ctx", (r.and_then(|r| r.ctx).unwrap_or(0) as f64 / 1024.).round()) };
                                    d.child(div().flex().items_center().gap(px(4.)).h(px(20.)).px(px(6.)).rounded(px(6.)).border_1().border_color(tint(t.success, 30.)).bg(tint(t.success, 10.)).text_size(px(10.5)).text_color(t.success).child(div().size(px(6.)).rounded_full().bg(t.success).with_animation("ld-pulse", Animation::new(Duration::from_millis(1600)).repeat(), |d, p| d.opacity(0.4 + 0.6 * (1. - (p * std::f32::consts::TAU).cos()) / 2.))).child(label))
                                }),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(11.5))
                                .text_color(t.muted_fg)
                                .child(if m.path.is_some() { format!("{} (not counted — stays in {})", fmt_bytes(m.bytes), m.source.clone().unwrap_or("its folder".into())) } else { fmt_bytes(m.bytes) })
                                .child("·")
                                .child(format!("{} params", fmt_params(m.params)))
                                .child("·")
                                .child(m.last_used.map(|u| format!("used {}", fmt_ago(u, now))).unwrap_or("never used".into()))
                                .when(m.tools == Some(true), |d| d.child(div().id(SharedString::from(format!("it-{}", m.id))).child(icon("wrench", 14., t.primary)).tooltip(kit::tip(if m.tool_format.as_deref() == Some("generic") { "Calls tools through llama.cpp's generic format — less reliable than a native one." } else { "Calls tools" }))))
                                .when(m.thinking == Some(true), |d| d.child(icon("brain", 14., t.info))),
                        ),
                )
                .child(Button::new(SharedString::from(format!("ic-{}", m.id))).ghost().small().icon(if self.checking.as_deref() == Some(&m.id) { ic("loader") } else { ic("shield-check") }).disabled(self.checking.is_some()).tooltip(if m.probe.is_some() { "Check again: whether it calls tools and can split work (about a minute)" } else { "Check it now: niti tests every model once before its first agent task" }).on_click(cx.listener(move |mv, _, _, cx| mv.check(cid.clone(), cx))))
                .when(loaded, |d| {
                    d.child(Button::new(SharedString::from(format!("iu-{}", m.id))).ghost().small().icon(ic("power")).tooltip("Unload — frees its memory; the next call loads it again").on_click(cx.listener(move |mv, _, _, cx| {
                        let id = uid.clone();
                        mv.run(cx, move |api| api.unload_model(&id), |_, _, _| {});
                    })))
                })
                .child(Button::new(SharedString::from(format!("id-{}", m.id))).ghost().small().icon(ic("trash")).tooltip(if m.path.is_some() { "Remove" } else { "Delete" }).on_click(cx.listener(move |mv, _, _, cx| mv.remove(&mm, cx))));
            list = list.child(row.with_animation(SharedString::from(format!("inst-in-{}", m.id)), Animation::new(Duration::from_millis(200 + i.min(10) as u64 * 20)), |d, p| d.opacity(p)));
        }
        col = col.child(
            kit::card(t)
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(div().flex().items_center().justify_between().border_b_1().border_color(t.border).px(px(16.)).py(px(12.)).child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("On this Mac")).child(div().flex().items_center().gap(px(6.)).text_size(px(12.)).text_color(t.muted_fg).child(icon("hard-drive", 14., t.muted_fg)).child(format!("{} in {} model{}", fmt_bytes(total), self.installed.len(), if self.installed.len() == 1 { "" } else { "s" }))))
                .child(list),
        );
        col.children(self.found_card(t, cx)).children(self.mlx_card(t, cx)).child(div().flex().items_center().gap(px(6.)).px(px(4.)).text_size(px(11.5)).text_color(t.muted_fg).child(icon("cpu", 14., t.muted_fg)).child("Models run on this Mac's GPU (GGUF on llama.cpp, MLX on Apple's MLX), one copy shared by every agent using it, and unload after 15 idle minutes.")).into_any_element()
    }

    fn found_card(&self, t: &Tokens, cx: &mut Context<Self>) -> Option<Div> {
        let waiting: Vec<FoundModel> = self.found.as_ref()?.iter().filter(|f| !f.added).cloned().collect();
        if waiting.is_empty() {
            return None;
        }
        let mut list = div().flex().flex_col();
        for (i, f) in waiting.iter().enumerate() {
            let id = f.id.clone();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(10.))
                    .when(i > 0, |d| d.border_t_1().border_color(t.border))
                    .child(model_mark(&f.repo, 36., t))
                    .child(div().flex_1().min_w_0().child(div().flex().items_center().gap(px(8.)).child(div().truncate().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child(model_name(&f.id))).child(format_badge(SharedString::from(format!("ff-{}", f.id)), Some(&f.format), t))).child(div().mt(px(2.)).truncate().text_size(px(11.5)).text_color(t.muted_fg).child(format!("{} · {} params{} · {}", fmt_bytes(f.bytes), fmt_params(f.params), f.context_length.map(|c| format!(" · {}k ctx", (c / 1024.).round())).unwrap_or_default(), f.source))))
                    .child(Button::new(SharedString::from(format!("fa-{}", f.id))).outline().small().icon(if self.found_busy.as_deref() == Some(&f.id) { ic("loader") } else { ic("add") }).label("Add").disabled(self.found_busy.is_some()).on_click(cx.listener(move |m, _, _, cx| m.add_found(id.clone(), cx)))),
            );
        }
        Some(
            kit::card(t)
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(div().border_b_1().border_color(t.border).px(px(16.)).py(px(12.)).child(div().flex().items_center().gap(px(6.)).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(icon("search", 14., t.muted_fg)).child("Found on this Mac")).child(div().text_size(px(12.)).text_color(t.muted_fg).child("Already downloaded by another app. Add one to use it in niti — no second download.")))
                .child(list),
        )
    }

    fn mlx_card(&self, t: &Tokens, cx: &mut Context<Self>) -> Option<Div> {
        let dev = self.device.as_ref()?;
        if !dev.mlx.supported {
            return None;
        }
        let installing = self.snap.runtime.values().find(|r| r.engine.as_deref() == Some("mlx") && r.state == "installing").cloned();
        let failed = self.snap.runtime.get("engine:mlx").filter(|r| r.state == "error").cloned();
        let sub: AnyElement = match (&installing, &failed) {
            (Some(s), _) => engine_install_bar(s, cx).into_any_element(),
            (None, Some(f)) => div().text_size(px(11.5)).text_color(t.destructive).child(format!("Install failed: {}", f.error.clone().unwrap_or_default())).into_any_element(),
            _ => div().text_size(px(11.5)).text_color(t.muted_fg).child(if dev.mlx.installed { format!("Installed{} · runs MLX models on Apple Silicon", dev.mlx.bytes.map(|b| format!(" · {}", fmt_bytes(b))).unwrap_or_default()) } else { "Downloads once (about 140 MB) the first time an MLX model runs.".into() }).into_any_element(),
        };
        Some(
            kit::card(t)
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .child(div().size(px(32.)).flex_none().rounded(px(R_LG - 2.)).bg(tint(t.pink, 12.)).flex().items_center().justify_center().child(icon("zap", 16., t.pink)))
                .child(div().flex_1().min_w_0().child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child("MLX engine")).child(sub))
                .when(installing.is_none(), |d| {
                    d.child(if dev.mlx.installed {
                        Button::new("mlx-rm").ghost().small().label("Remove").on_click(cx.listener(|m, _, _, cx| m.mlx(false, cx)))
                    } else {
                        Button::new("mlx-in").outline().small().label("Install now").on_click(cx.listener(|m, _, _, cx| m.mlx(true, cx)))
                    })
                }),
        )
    }

    fn sheet(&mut self, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let repo = self.open.clone()?;
        let detail = self.details.get(&repo).cloned();
        let m: Option<CatalogModel> = detail.as_ref().map(|d| d.model.clone()).or_else(|| self.result.as_ref().and_then(|r| r.models.iter().find(|m| m.repo == repo).cloned()));
        if self.chosen.is_empty()
            && let Some(m) = &m {
                self.chosen = m.pick.as_ref().map(|p| p.quant.clone()).or(m.quants.first().map(|q| q.quant.clone())).unwrap_or_default();
            }
        let now = now_ms();
        let close = Button::new("sheet-close").ghost().small().icon(ic("x")).on_click(cx.listener(|m, _, _, cx| {
            m.open = None;
            cx.notify();
        }));
        let content: AnyElement = match &m {
            None => div().px(px(24.)).pt(px(24.)).child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child("Loading…")).child(div().text_size(px(13.)).text_color(t.muted_fg).child(self.detail_err.clone().unwrap_or(repo.clone()))).into_any_element(),
            Some(m) => {
                let fact = |ic_name: &str, label: &str, value: String, mono: bool| div().min_w_0().rounded(px(R_LG - 2.)).border_1().border_color(t.border).bg(t.background.opacity(0.6)).px(px(10.)).py(px(8.)).child(div().text_size(px(11.5)).text_color(t.muted_fg).child({ let _ = ic_name; label.to_string() })).child(div().mt(px(2.)).truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).when(mono, |d| d.font_family(MONO).text_size(px(12.))).child(value));
                let header = div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .border_b_1()
                    .border_color(t.border)
                    .px(px(24.))
                    .pt(px(24.))
                    .pb(px(20.))
                    .child(div().flex().items_start().gap(px(14.)).pr(px(32.)).child(model_mark(&m.repo, 44., t).rounded(px(R_LG))).child(div().min_w_0().child(div().truncate().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(m.name.clone())).child(div().truncate().font_family(MONO).text_size(px(12.)).text_color(t.muted_fg).child(m.repo.clone()))))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .when_some(m.pick.as_ref().map(|p| p.fit.clone()), |d, f| d.child(fit_badge("sheet-fit", &f, t)))
                            .child(format_badge("sheet-fmt", Some(&m.format), t))
                            .child(capability_badges("sheet", m.tools, m.thinking, m.license.as_deref(), t))
                            .when(m.gated, |d| d.child(div().flex().items_center().gap(px(4.)).h(px(20.)).px(px(6.)).rounded(px(6.)).border_1().border_color(tint(t.warning, 30.)).bg(tint(t.warning, 10.)).text_size(px(10.5)).text_color(t.warning).child(icon("lock", 12., t.warning)).child("Gated"))),
                    )
                    .child(
                        div()
                            .grid()
                            .grid_cols(3)
                            .gap(px(8.))
                            .child(fact("layers", "Parameters", fmt_params(m.params), false))
                            .child(fact("scan-text", "Context", m.context_length.map(|c| format!("{}k tokens", (c / 1024.).round())).unwrap_or("—".into()), false))
                            .child(fact("arrow-down-to-line", "Downloads", format!("{}/mo", fmt_count(m.downloads)), false))
                            .child(fact("heart", "Likes", fmt_count(m.likes), false))
                            .child(fact("clock", "Updated", m.last_modified.as_deref().and_then(parse_iso).map(|ms| fmt_ago(ms, now)).unwrap_or("—".into()), false))
                            .child(fact("sparkles", "Architecture", m.architecture.clone().unwrap_or("—".into()), true)),
                    );
                let readme: AnyElement = match &detail {
                    Some(d) if !d.readme.is_empty() => div().rounded(px(R_LG)).bg(t.muted.opacity(0.45)).px(px(20.)).py(px(18.)).text_color(t.foreground.opacity(0.88)).child(TextView::markdown("sheet-readme", d.readme.clone()).style(kit::prose_style(t)).text_size(px(13.5)).selectable(true)).into_any_element(),
                    Some(_) => div().text_size(px(12.5)).text_color(t.muted_fg).child("This repo has no model card.").into_any_element(),
                    None => match &self.detail_err {
                        // The card is extra; a failure to fetch it is a quiet line, not an alarm.
                        Some(_) => div().text_size(px(12.5)).text_color(t.muted_fg).child("The model card couldn't be loaded.").into_any_element(),
                        None => div().flex().flex_col().gap(px(8.)).child(div().h(px(16.)).w(relative(0.75)).rounded(px(6.)).bg(t.muted)).child(div().h(px(16.)).w_full().rounded(px(6.)).bg(t.muted)).child(div().h(px(16.)).w(relative(0.83)).rounded(px(6.)).bg(t.muted)).into_any_element(),
                    },
                };
                let hf = format!("https://huggingface.co/{}", m.repo);
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .child(header)
                    .child(
                        div()
                            .id("sheet-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(24.))
                                    .px(px(24.))
                                    .py(px(20.))
                                    .child(self.quant_picker(m, detail.as_ref(), t, cx))
                                    .children(self.check_section(&m.repo, t, cx))
                                    .when(m.gated, |d| d.child(div().rounded(px(R_LG - 2.)).border_1().border_color(tint(t.warning, 30.)).bg(tint(t.warning, 8.)).px(px(12.)).py(px(10.)).text_size(px(12.5)).text_color(t.warning).child("Its authors ask you to accept their terms on huggingface.co before downloading, which niti can't do for you. Search for the model's name to find an open upload of the same weights.")))
                                    .child(div().child(div().mb(px(8.)).flex().items_center().justify_between().child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("Model card")).child(Button::new("sheet-hf").ghost().xsmall().label("Hugging Face").icon(ic("external-link")).on_click(move |_, _, cx| cx.open_url(&hf)))).child(readme)),
                            ),
                    )
                    .into_any_element()
            }
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .child(div().id("sheet-scrim").absolute().inset_0().occlude().bg(t.scrim).on_click(cx.listener(|m, _, _, cx| {
                    m.open = None;
                    cx.notify();
                })))
                .child(
                    div()
                        .id("model-sheet")
                        .absolute()
                        .top(px(8.))
                        .bottom(px(8.))
                        .right(px(8.))
                        .w(px(640.))
                        .max_w(relative(0.92))
                        .bg(t.background)
                        .rounded(px(R_XL))
                    .overflow_hidden()
                    .border_1()
                        .border_color(t.border)
                        .shadow_2xl()
                        .occlude()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(content)
                        .child(div().absolute().right(px(12.)).top(px(12.)).child(close))
                        .with_animation(SharedString::from(format!("sheet-{repo}")), Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()), |d, p| d.right(px(8. - (1. - p) * 60.)).opacity(p)),
                )
                .into_any_element(),
        )
    }

    fn quant_picker(&self, m: &CatalogModel, detail: Option<&ModelDetail>, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        if m.quants.is_empty() {
            return div().text_size(px(12.5)).text_color(t.muted_fg).child("No downloadable GGUF files in this repo.").into_any_element();
        }
        let chosen = self.chosen.clone();
        let q = m.quants.iter().find(|x| x.quant == chosen).cloned();
        let fit: Option<Fit> = detail.and_then(|d| d.fits.get(&chosen).cloned()).or_else(|| m.pick.as_ref().filter(|p| p.quant == chosen).map(|p| p.fit.clone()));
        let id = format!("{}:{}", m.repo, chosen);
        let download = self.snap.downloads.get(&id);
        let mut ordered: Vec<_> = m.quants.iter().filter(|x| x.bpw < 16.).cloned().collect();
        ordered.extend(m.quants.iter().filter(|x| x.bpw >= 16.).cloned());
        let mut grid = div().grid().grid_cols(4).gap(px(6.)).w_full();
        for x in &ordered {
            let f = detail.and_then(|d| d.fits.get(&x.quant));
            // How it fits, as a label cut into the card's lower-right corner.
            let fit_tag = f.map(|f| match f.tier.as_str() {
                "runs-well" => ("Runs well", t.success),
                "tight" => ("Tight", t.warning),
                _ => ("Won't fit", t.destructive),
            });
            let on = x.quant == chosen;
            let qv = x.quant.clone();
            let p = t.primary;
            grid = grid.child(
                div()
                    .id(SharedString::from(format!("qp-{}", x.quant)))
                    .relative()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .rounded(px(R_LG - 2.))
                    .border_1()
                    .px(px(10.))
                    .pt(px(8.))
                    .when(fit_tag.is_some(), |d| d.pb(px(28.)))
                    .when(fit_tag.is_none(), |d| d.pb(px(8.)))
                    .cursor_pointer()
                    .when(on, |d| d.border_color(t.brand).bg(t.brand).text_color(t.brand_fg))
                    .when(!on, |d| d.border_color(t.border).hover(|s| s.bg(t.accent)))
                    .child(div().flex().w_full().items_center().gap(px(6.)).font_family(MONO).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).child(quant_label(&x.quant, &m.repo)).when(m.pick.as_ref().is_some_and(|pk| pk.quant == x.quant), |d| d.child(div().ml_auto().px(px(6.)).rounded(px(5.)).bg(if on { t.brand_fg } else { p }).text_color(if on { t.brand } else { t.primary_fg }).font_family(super::theme::FONT).text_size(px(10.)).child("Pick"))))
                    .child(div().text_size(px(11.)).text_color(if on { t.brand_fg.opacity(0.7) } else { t.muted_fg }).child(format!("{}{}", x.size.map(|s| format!("{}{}", if x.estimated == Some(true) { "~" } else { "" }, fmt_bytes(s))).unwrap_or("size unknown".into()), if m.installed.contains(&x.quant) { " · installed" } else { "" })))
                    .when_some(fit_tag, |d, (label, fill)| d.child(div().absolute().right_0().bottom_0().pl(px(9.)).pr(px(10.)).py(px(3.)).rounded_tl(px(R_MD)).rounded_br(px(R_LG - 3.)).bg(fill).text_color(t.on_tone).text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).child(label)))
                    .on_click(cx.listener(move |mv, _, _, cx| {
                        mv.chosen = qv.clone();
                        cx.notify();
                    })),
            );
        }
        let (r1, q1, n1, cid) = (m.repo.clone(), chosen.clone(), m.name.clone(), id.clone());
        let action = self.download_action(&format!("sheet-{}", m.repo), m.installed.contains(&chosen), download, m.gated || fit.as_ref().is_some_and(|f| f.tier == "wont-fit"), if m.gated { "Gated by its authors." } else { "Needs more memory than this Mac has — pick a smaller quantization." }, q.as_ref().and_then(|q| q.size), move |mv, cx| mv.start(r1.clone(), q1.clone(), n1.clone(), cx), move |mv, cx| mv.cancel(cid.clone(), cx), t, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("Quantization"))
            .child(grid)
            .child(
                kit::card(t)
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(14.))
                    .py(px(12.))
                    .child(div().flex_1().min_w_0().child(div().flex().items_center().gap(px(8.)).text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(div().font_family(MONO).child(quant_label(&chosen, &m.repo))).when_some(fit.clone(), |d, f| d.child(fit_badge("qp-fit", &f, t)))).child(div().text_size(px(11.5)).text_color(t.muted_fg).child(format!("{}{}", q.as_ref().filter(|q| q.files.len() > 1).map(|q| format!("{} files · ", q.files.len())).unwrap_or_default(), fit.as_ref().map(|f| format!("needs about {} at a {}k context", fmt_bytes(f.need), (f.ctx / 1024.).round())).unwrap_or("checking the fit…".into())))))
                    .child(div().min_w(px(192.)).flex().justify_end().child(action)),
            )
            .when_some(download.filter(|d| d.state == "error").and_then(|d| d.error.clone()), |d, e| d.child(div().text_size(px(12.)).text_color(t.destructive).child(e)))
            .into_any_element()
    }

    fn check_section(&self, repo: &str, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mine: Vec<InstalledModel> = self.installed.iter().filter(|x| x.repo == repo).cloned().collect();
        if mine.is_empty() {
            return None;
        }
        let now = now_ms();
        let mut col = div().flex().flex_col().gap(px(8.)).child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("niti's check"));
        for x in mine {
            let busy = self.checking.as_deref() == Some(&x.id);
            let id = x.id.clone();
            let mut card = div().rounded(px(R_LG)).border_1().border_color(t.border).bg(t.card.opacity(0.6)).px(px(16.)).py(px(12.)).child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().font_family(MONO).text_size(px(12.)).child(quant_label(&x.quant, &x.repo)))
                    .children(readiness_badge(SharedString::from(format!("cs-{}", x.id)), x.probe.as_ref(), busy, cx))
                    .child(div().ml_auto().child(Button::new(SharedString::from(format!("cs-run-{}", x.id))).outline().xsmall().icon(if busy { ic("loader") } else { ic("shield-check") }).label(if x.probe.is_some() { "Check again" } else { "Check now" }).disabled(self.checking.is_some()).on_click(cx.listener(move |m, _, _, cx| m.check(id.clone(), cx))))),
            );
            card = match &x.probe {
                Some(p) => {
                    let mut notes = div().mt(px(8.)).flex().flex_col().gap(px(2.)).pl(px(4.)).text_size(px(12.5)).text_color(t.muted_fg);
                    for n in &p.notes {
                        notes = notes.child(div().flex().gap(px(6.)).child("•").child(n.clone()));
                    }
                    let tool = match p.tool_mode.as_str() {
                        "native" => "on its own",
                        "forced" => "when niti makes it",
                        "text" => "as text niti reads",
                        _ => "never",
                    };
                    let pair = |k: &str, v: String| [div().text_color(t.muted_fg).child(k.to_string()), div().child(v)];
                    let mut dl = div().mt(px(8.)).grid().grid_cols(2).gap_x(px(16.)).gap_y(px(4.)).text_size(px(12.));
                    for el in pair("Calls tools", tool.to_string()).into_iter().chain(pair("Splits work for a team", if p.plan_mode == "none" { "no — niti splits by role".into() } else { "yes".into() })).chain(pair("Thinks before answering", if p.thinking == "none" { "no".into() } else { "yes".into() })) {
                        dl = dl.child(el);
                    }
                    if let Some(tps) = p.tokens_per_sec {
                        for el in pair("Speed", format!("about {} tokens/s", tps.round())) {
                            dl = dl.child(el);
                        }
                    }
                    for el in pair("Checked", format!("{} on {}", fmt_ago(p.checked_at, now), p.engine)) {
                        dl = dl.child(el);
                    }
                    card.child(notes).child(dl)
                }
                None => card.child(div().mt(px(8.)).text_size(px(12.5)).text_color(t.muted_fg).child("Not checked yet. niti tests it once (about a minute) before its first agent task, to learn how to drive it.")),
            };
            col = col.child(card);
        }
        Some(col.into_any_element())
    }
}

/// "2025-07-30T12:00:00.000Z" → ms since the epoch (UTC).
fn parse_iso(s: &str) -> Option<i64> {
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-').map(|x| x.parse::<i64>().ok());
    let (y, mo, da) = (d.next()??, d.next()??, d.next()??);
    let time = time.trim_end_matches('Z');
    let mut tp = time.split(':');
    let h: i64 = tp.next()?.parse().ok()?;
    let mi: i64 = tp.next()?.parse().ok()?;
    let sec: f64 = tp.next().and_then(|x| x.split(['+', '-']).next()).and_then(|x| x.parse().ok()).unwrap_or(0.);
    let days = crate::state::stats::days_from_civil(y, mo, da);
    Some(((days * 86400 + h * 3600 + mi * 60) as f64 * 1000. + sec * 1000.) as i64)
}

pub fn render(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let view = match ws.pages.get(&Page::Models) {
        Some(v) => v.clone(),
        None => {
            let me = cx.entity().downgrade();
            let api = ws.api.clone();
            let v: AnyView = cx.new(|cx| ModelsView::new(me, api, window, cx)).into();
            ws.pages.insert(Page::Models, v.clone());
            if let Some(demo) = ws.demo_models.clone() {
                demo_catalog(ws, demo, cx);
            }
            v
        }
    };
    view.into_any_element()
}

/// For the checks: the tab shown, the catalogue's size, an error if any, installed count,
/// whether a sheet is open.
pub fn probe_for_harness(ws: &Workspace, cx: &App) -> Option<(String, usize, Option<String>, usize, bool, bool)> {
    let m = ws.pages.get(&Page::Models)?.clone().downcast::<ModelsView>().ok()?;
    let m = m.read(cx);
    Some((m.tab.clone(), m.result.as_ref().map(|r| r.models.len()).unwrap_or(0), m.error.clone(), m.installed.len(), m.open.is_some(), m.loading))
}

/// For the checks: switch tab, open the first model's sheet, close it.
pub fn act_for_harness(ws: &mut Workspace, act: &str, cx: &mut Context<Workspace>) {
    let Some(v) = ws.pages.get(&Page::Models) else { return };
    let Ok(m) = v.clone().downcast::<ModelsView>() else { return };
    let act = act.to_string();
    m.update(cx, |m, cx| match act.as_str() {
        "open-first" => {
            if let Some(repo) = m.result.as_ref().and_then(|r| r.models.first()).map(|x| x.repo.clone()) {
                m.open_sheet(&repo, cx);
            }
        }
        "close" => {
            m.open = None;
            cx.notify();
        }
        tab => m.set_tab(tab, cx),
    });
}

/// For the demo: show this catalogue as if Hugging Face had returned it, in every tab.
pub fn demo_catalog(ws: &mut Workspace, result: CatalogResult, cx: &mut Context<Workspace>) {
    ws.demo_models = Some(result.clone());
    let Some(v) = ws.pages.get(&Page::Models) else { return };
    let Ok(m) = v.clone().downcast::<ModelsView>() else { return };
    m.update(cx, |m, cx| {
        for tab in ["recommended", "all"] {
            let saved = m.tab.clone();
            m.tab = tab.into();
            let key = m.query();
            m.cache.insert(key, result.clone());
            m.tab = saved;
        }
        m.result = Some(result);
        m.demo = true;
        m.loading = false;
        m.error = None;
        m.shown_key = None;
        cx.notify();
    });
}
