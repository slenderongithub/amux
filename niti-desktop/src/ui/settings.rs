//! Settings (niti-app/.../features/settings): appearance, the team, provider keys, web search,
//! agent behaviour, integrations, the worktree, history and about, one section at a time.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, Sizable as _};
use std::time::Duration;

use super::app::{ToastKind, prefs, set_accent, set_appearance};
use super::theme::{Accent, Appearance};
use super::kit::{self, ic, icon};
use super::theme::{MONO, R_LG, R_MD, R_XL, Tokens, tint, tokens};
use super::workspace::{Answer, Confirm, Page, Workspace};
use crate::core::api::Api;
use crate::core::types::{Checkpoint, Credential, Providers, WorktreeStatus, now_ms};
use crate::state::format::{fmt_ago, short_path};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Section {
    Appearance,
    Team,
    Providers,
    Web,
    Behaviour,
    Integrations,
    Worktree,
    History,
    About,
}

const SECTIONS: &[(Section, &str, &str)] = &[
    (Section::Appearance, "Appearance", "palette"),
    (Section::Team, "Team", "users"),
    (Section::Providers, "Providers & keys", "key"),
    (Section::Web, "Web search", "globe"),
    (Section::Behaviour, "Agent behaviour", "sliders"),
    (Section::Integrations, "Integrations", "plug"),
    (Section::Worktree, "Worktree", "git-branch"),
    (Section::History, "History", "history"),
    (Section::About, "About", "info"),
];

pub struct SettingsView {
    ws: WeakEntity<Workspace>,
    api: Api,
    section: Section,
    providers: Option<Providers>,
    creds: Vec<Credential>,
    filter: Entity<InputState>,
    editing: Option<(String, String)>,
    key_input: Entity<InputState>,
    key_busy: bool,
    web: Option<(bool, bool)>,
    web_key: Entity<InputState>,
    web_busy: bool,
    web_err: Option<String>,
    outputs: std::collections::HashMap<&'static str, String>,
    worktree: Option<WorktreeStatus>,
    wt_busy: bool,
    checkpoints: Option<Vec<Checkpoint>>,
    cp_epoch: Option<u64>,
    rewind_n: Entity<InputState>,
    branch: Entity<InputState>,
    loaded: std::collections::HashSet<Section>,
    _subs: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(ws: WeakEntity<Workspace>, api: Api, window: &mut Window, cx: &mut Context<Self>) -> SettingsView {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter providers…"));
        let key_input = cx.new(|cx| InputState::new(window, cx).placeholder("sk-…").masked(true));
        let web_key = cx.new(|cx| InputState::new(window, cx).placeholder("tvly-…").masked(true));
        let rewind_n = cx.new(|cx| InputState::new(window, cx).default_value("1"));
        let branch = cx.new(|cx| InputState::new(window, cx).placeholder("before-refactor"));
        let subs = vec![
            cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe_in(&key_input, window, |s, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    s.save_key(window, cx);
                }
                cx.notify();
            }),
            cx.subscribe_in(&web_key, window, |s, _, ev: &InputEvent, window, cx| {
                match ev {
                    InputEvent::PressEnter { .. } => s.save_web(window, cx),
                    InputEvent::Change => s.web_err = None,
                    _ => {}
                }
                cx.notify();
            }),
            cx.subscribe(&rewind_n, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe(&branch, |_, _, _: &InputEvent, cx| cx.notify()),
        ];
        SettingsView {
            ws,
            api,
            section: Section::Appearance,
            providers: None,
            creds: Vec::new(),
            filter,
            editing: None,
            key_input,
            key_busy: false,
            web: None,
            web_key,
            web_busy: false,
            web_err: None,
            outputs: Default::default(),
            worktree: None,
            wt_busy: false,
            checkpoints: None,
            cp_epoch: None,
            rewind_n,
            branch,
            loaded: Default::default(),
            _subs: subs,
        }
    }

    pub fn pick(&mut self, s: Section, cx: &mut Context<Self>) {
        self.section = s;
        cx.notify();
    }

    fn run<T: Send + 'static>(&self, cx: &mut Context<Self>, f: impl FnOnce(&Api) -> anyhow::Result<T> + Send + 'static, done: impl FnOnce(&mut Self, anyhow::Result<T>, &mut Context<Self>) + 'static) {
        let api = self.api.clone();
        let task = cx.background_executor().spawn(async move { f(&api) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| {
                done(s, r, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn toast(&self, kind: ToastKind, title: impl Into<SharedString>, body: Option<String>, cx: &mut App) {
        let title = title.into();
        let _ = self.ws.update(cx, |w, cx| w.toast(kind, title, body, cx));
    }

    fn ws(&self, cx: &mut App, f: impl FnOnce(&mut Workspace, &mut Context<Workspace>)) {
        let _ = self.ws.update(cx, f);
    }

    fn slash(&self, text: String, cx: &mut App) {
        self.ws(cx, move |w, cx| w.run_slash(&text, cx));
    }

    // --- loading, once per section and again after a change ---------------------------------

    fn load(&mut self, s: Section, cx: &mut Context<Self>) {
        match s {
            Section::Providers => {
                self.run(cx, |api| Ok((api.providers()?, api.credentials()?)), |s, r, _| {
                    if let Ok((p, c)) = r {
                        s.providers = Some(p);
                        s.creds = c;
                    }
                });
            }
            Section::Web => self.run(cx, |api| api.web_search(), |s, r, _| {
                s.web = Some(match r {
                    Ok(v) => (v.get("configured").and_then(|x| x.as_bool()).unwrap_or(false), v.get("saved").and_then(|x| x.as_bool()).unwrap_or(false)),
                    Err(_) => (false, false),
                });
            }),
            Section::Integrations => {
                for name in ["skills", "permissions"] {
                    self.run(cx, move |api| api.run_command(name, ""), move |s, r, _| {
                        let text = match r {
                            Ok(c) if !c.message.is_empty() => c.message,
                            Ok(_) => "(nothing)".into(),
                            Err(e) => e.to_string(),
                        };
                        s.outputs.insert(name, text);
                    });
                }
            }
            Section::Worktree => self.run(cx, |api| api.worktree(), |s, r, _| s.worktree = Some(r.unwrap_or(WorktreeStatus { active: Some(false), ..Default::default() }))),
            Section::History => self.run(cx, |api| api.checkpoints(40), |s, r, _| s.checkpoints = Some(r.unwrap_or_default())),
            _ => {}
        }
    }

    fn save_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, label)) = self.editing.clone() else { return };
        let v = self.key_input.read(cx).value().trim().to_string();
        if v.is_empty() || self.key_busy {
            return;
        }
        self.key_busy = true;
        let is_url = v.to_lowercase().starts_with("http://") || v.to_lowercase().starts_with("https://");
        let id2 = id.clone();
        self.run(cx, move |api| if is_url { api.save_credential(&id2, "local", None, Some(&v)) } else { api.save_credential(&id2, "api", Some(&v), None) }, move |s, r, cx| {
            s.key_busy = false;
            match r {
                Ok(ok) => {
                    let agents: Vec<String> = ok.agents.clone();
                    s.toast(ToastKind::Success, format!("{label} {} saved", if is_url { "endpoint" } else { "key" }), (!agents.is_empty()).then(|| format!("In use by {} right away.", agents.join(", "))), cx);
                    s.editing = None;
                    s.load(Section::Providers, cx);
                    s.ws(cx, |w, cx| w.refresh_session(cx));
                }
                Err(e) => s.toast(ToastKind::Error, e.to_string(), None, cx),
            }
        });
        let _ = window;
    }

    fn remove_cred(&self, id: String, label: String, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        self.ws(cx, move |w, cx| {
            w.ask(
                Confirm {
                    title: format!("Remove the {label} credential?").into(),
                    description: format!("Agents using {id} will fail until a new key is added. This affects every project and the terminal app.").into(),
                    confirm: "Remove".into(),
                    alt: None,
                    destructive: true,
                    on_answer: Box::new(move |a, _, _, cx| {
                        if a != Answer::Confirm {
                            return;
                        }
                        let id = id.clone();
                        let _ = me.update(cx, move |s, cx| {
                            let id2 = id.clone();
                            s.run(cx, move |api| api.remove_credential(&id2), move |s, r, cx| match r {
                                Ok(_) => {
                                    s.toast(ToastKind::Success, format!("Removed the {id} credential"), None, cx);
                                    s.load(Section::Providers, cx);
                                }
                                Err(e) => s.toast(ToastKind::Error, e.to_string(), None, cx),
                            });
                        });
                    }),
                },
                cx,
            )
        });
    }

    fn save_web(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.web_key.read(cx).value().trim().to_string();
        if key.is_empty() || self.web_busy {
            return;
        }
        self.web_busy = true;
        self.web_err = None;
        let input = self.web_key.clone();
        let handle = window.window_handle();
        self.run(cx, move |api| api.save_web_search_key(&key), move |s, r, cx| {
            s.web_busy = false;
            match r {
                Ok(_) => {
                    let _ = handle.update(cx, |_, window, cx| input.update(cx, |i, cx| i.set_value("", window, cx)));
                    s.toast(ToastKind::Success, "Web search is on", Some("Agents with the web tools can now search.".into()), cx);
                    s.load(Section::Web, cx);
                }
                Err(e) => s.web_err = Some(e.to_string()),
            }
        });
    }

    fn worktree_act(&mut self, merge: bool, cx: &mut Context<Self>) {
        self.wt_busy = true;
        self.run(cx, move |api| if merge { api.merge_worktree() } else { api.discard_worktree() }, |s, r, cx| {
            s.wt_busy = false;
            match r {
                Ok(o) => {
                    let msg = o.message.clone().filter(|m| !m.is_empty()).unwrap_or(if o.ok { "Done".to_string() } else { "Failed".to_string() });
                    s.toast(if o.ok { ToastKind::Success } else { ToastKind::Error }, msg, None, cx);
                }
                Err(e) => s.toast(ToastKind::Error, e.to_string(), None, cx),
            }
            s.load(Section::Worktree, cx);
        });
    }
}

// --- building blocks -----------------------------------------------------------------------

fn heading(title: &str, description: Option<&str>, t: &Tokens) -> Div {
    div().h(px(56.)).flex().flex_col().justify_center().child(div().truncate().text_size(px(23.)).line_height(px(30.)).font_weight(FontWeight::MEDIUM).child(title.to_string())).when(description.is_some() && false, |d| d.text_color(t.muted_fg))
}

fn row(title: &str, description: Option<AnyElement>, icon_name: Option<&str>, control: impl IntoElement, first: bool, t: &Tokens) -> Div {
    div()
        .flex()
        .min_h(px(56.))
        .items_center()
        .gap(px(16.))
        .py(px(10.))
        .when(!first, |d| d.border_t_1().border_color(t.border))
        .when(icon_name.is_some() && false, |d| d)
        .child(div().flex_1().min_w_0().child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child(title.to_string())).when_some(description, |d, s| d.child(div().text_size(px(12.)).line_height(px(18.)).text_color(t.muted_fg).child(s))))
        .child(div().flex_none().child(control))
}

fn desc(s: &str) -> Option<AnyElement> {
    Some(div().child(s.to_string()).into_any_element())
}

fn rows_card(rows: Vec<Div>, t: &Tokens) -> Div {
    kit::card(t).px(px(20.)).py(px(4.)).children(rows)
}

fn titled_card(title: &str, ic_name: &str, description: &str, body: impl IntoElement, action: Option<AnyElement>, t: &Tokens) -> Div {
    kit::card(t)
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(20.))
        .child(div().flex().items_start().gap(px(12.)).child(div().flex_1().min_w_0().child(div().flex().items_center().gap(px(8.)).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(icon(ic_name, 16., t.muted_fg)).child(title.to_string())).child(div().mt(px(2.)).text_size(px(12.)).text_color(t.muted_fg).child(description.to_string()))).children(action))
        .child(body)
}

fn pre(id: &str, text: String, max_h: f32, t: &Tokens) -> Stateful<Div> {
    div().id(SharedString::from(id.to_string())).max_h(px(max_h)).overflow_y_scroll().rounded(px(R_LG - 2.)).border_1().border_color(t.border).bg(t.muted.opacity(0.4)).p(px(12.)).font_family(MONO).text_size(px(11.5)).line_height(px(18.)).text_color(t.muted_fg).child(text)
}

fn tone_badge(text: &str, ic_name: Option<&str>, c: Hsla, _t: &Tokens) -> Div {
    div().flex().items_center().gap(px(4.)).h(px(22.)).px(px(8.)).rounded(px(6.)).border_1().border_color(tint(c, 30.)).bg(tint(c, 10.)).text_size(px(12.)).text_color(c).when_some(ic_name, |d, n| d.child(icon(n, 12., c))).child(text.to_string())
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        if self.loaded.insert(self.section) {
            self.load(self.section, cx);
        }
        if self.section == Section::History {
            let epoch = self.ws.upgrade().map(|w| w.read(cx).s.file_epoch);
            if epoch != self.cp_epoch {
                self.cp_epoch = epoch;
                self.load(Section::History, cx);
            }
        }
        let mut nav = div().flex().flex_col().gap(px(2.));
        let active_idx = SECTIONS.iter().position(|s| s.0 == self.section).unwrap_or(0);
        nav = nav.child(div().absolute().left_0().right_0().h(px(32.)).rounded(px(R_MD - 2.)).border_1().border_color(t.border).bg(t.background).shadow_sm().with_spring("settings-nav", kit::spring(kit::motion::SNAPPY, px(active_idx as f32 * 34.), cx), |d, y| d.top(y)));
        for (s, label, ic_name) in SECTIONS {
            let on = *s == self.section;
            let s2 = *s;
            nav = nav.child(
                div()
                    .id(SharedString::from(format!("set-{label}")))
                    .relative()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .rounded(px(R_MD - 2.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(if on { t.foreground } else { t.muted_fg })
                    .when(!on, |d| d.hover(|st| st.bg(t.accent)))
                    .child(icon(ic_name, 16., if on { t.primary } else { t.muted_fg }))
                    .child(label.to_string())
                    .on_click(cx.listener(move |v, _, _, cx| v.pick(s2, cx))),
            );
        }
        let body: Vec<AnyElement> = match self.section {
            Section::Appearance => self.appearance(&t, window, cx),
            Section::Team => self.team(&t, cx),
            Section::Providers => self.providers_section(&t, cx),
            Section::Web => self.web_section(&t, cx),
            Section::Behaviour => self.behaviour(&t, cx),
            Section::Integrations => self.integrations(&t, cx),
            Section::Worktree => self.worktree_section(&t, cx),
            Section::History => self.history(&t, cx),
            Section::About => self.about(&t, cx),
        };
        let section_key = format!("{:?}", self.section);
        // Two panes apart: the sections, and the section open.
        div()
            .relative()
            .size_full()
            .flex()
            .gap(px(8.))
            .child(kit::pane(&t).w(px(224.)).flex_none().px(px(12.)).py(px(20.)).child(div().mb(px(12.)).h(px(32.)).flex().items_center().px(px(10.)).text_size(px(18.)).font_weight(FontWeight::MEDIUM).child("Settings")).child(div().relative().child(nav)))
            .child(
                kit::pane(&t).flex_1().min_w_0().child(div().id("settings-scroll").size_full().overflow_y_scroll().child(
                    div()
                        .mx_auto()
                        .w_full()
                        .max_w(px(768.))
                        .flex()
                        .flex_col()
                        .gap(px(16.))
                        .px(px(24.))
                        .py(px(24.))
                        .children(body)
                        .with_animation(SharedString::from(format!("set-{section_key}")), Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()), |d, p| d.opacity(p).mt(px((1. - p) * 6.))),
                )),
            )
            .children(self.key_dialog(&t, cx))
    }
}

impl SettingsView {
    fn appearance(&mut self, t: &Tokens, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let current = prefs(cx).appearance;
        let mut grid = div().grid().grid_cols(3).gap(px(12.));
        for (a, label, ic_name) in [(Appearance::Light, "Light", "sun"), (Appearance::Dark, "Dark", "moon"), (Appearance::System, "System", "monitor")] {
            let on = current == a;
            let (bg, fg, card, accent) = match a {
                Appearance::Light => (rgb(0xf3f3f3), rgb(0x171717), rgb(0xffffff), prefs(cx).accent.swatch(false).0),
                Appearance::Dark => (rgb(0x0a0a0a), rgb(0xededed), rgb(0x161616), prefs(cx).accent.swatch(true).0),
                Appearance::System => (rgb(0xf3f3f3), rgb(0x8f8f8f), rgb(0xffffff), prefs(cx).accent.swatch(true).0),
            };
            let mock = |bg: Rgba, fg: Rgba, card: Rgba, accent: Hsla| {
                div()
                    .absolute()
                    .inset(px(10.))
                    .flex()
                    .gap(px(6.))
                    .child(div().w(relative(0.25)).flex().flex_col().gap(px(4.)).rounded(px(6.)).bg(card).p(px(6.)).child(div().h(px(6.)).rounded_full().bg(accent)).child(div().h(px(6.)).rounded_full().bg(fg).opacity(0.25)).child(div().h(px(6.)).rounded_full().bg(fg).opacity(0.25)))
                    .child(div().flex_1().flex().flex_col().gap(px(6.)).rounded(px(6.)).bg(card).p(px(8.)).child(div().h(px(6.)).w(relative(0.66)).rounded_full().bg(fg).opacity(0.5)).child(div().h(px(6.)).w(relative(0.5)).rounded_full().bg(fg).opacity(0.25)).child(div().mt(px(6.)).h(px(16.)).rounded(px(4.)).bg(accent).opacity(0.85)))
                    .bg(bg)
            };
            let preview = match a {
                // System: the two halves side by side, light and dark.
                // Each half is rounded on its own outer side: GPUI clips to the box, not its corners.
                Appearance::System => div()
                    .relative()
                    .h(px(96.))
                    .rounded(px(R_LG - 2.))
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .child(div().relative().flex_1().h_full().rounded_l(px(R_LG - 3.)).bg(rgb(0xf3f3f3)).child(mock(rgb(0xf3f3f3), rgb(0x171717), rgb(0xffffff), prefs(cx).accent.swatch(false).0).rounded(px(6.))))
                    .child(div().relative().flex_1().h_full().rounded_r(px(R_LG - 3.)).bg(rgb(0x0a0a0a)).child(mock(rgb(0x0a0a0a), rgb(0xededed), rgb(0x161616), prefs(cx).accent.swatch(true).0).rounded(px(6.)))),
                _ => div().relative().h(px(96.)).overflow_hidden().rounded(px(R_LG - 2.)).border_1().border_color(t.border).bg(bg).child(mock(bg, fg, card, accent)),
            };
            let p = t.primary;
            grid = grid.child(
                div()
                    .id(SharedString::from(format!("theme-{label}")))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .rounded(px(R_XL - 4.))
                    .border_1()
                    .p(px(10.))
                    .cursor_pointer()
                    .bg(t.card)
                    .when(on, |d| d.border_color(p).shadow_sm())
                    .when(!on, |d| d.border_color(t.border).hover(|s| s.bg(t.accent)))
                    .child(preview)
                    .child(div().flex().items_center().gap(px(8.)).text_size(px(13.)).child(icon(ic_name, 14., t.foreground)).child(label).when(on, |d| d.child(div().ml_auto().child(icon("check", 14., p)))))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        set_appearance(a, Some(window), cx);
                        cx.notify();
                    })),
            );
        }
        // The accent: niti's pastels, worn by every selection, the current page and the focus ring.
        let chosen = prefs(cx).accent;
        // Spread across the card's width, wrapping only when the window is narrow.
        let mut swatches = div().flex().flex_wrap().items_center().justify_between().gap_y(px(12.)).gap_x(px(6.));
        for a in Accent::ALL {
            let on = chosen == a;
            let (fill, ink) = a.swatch(t.dark);
            swatches = swatches.child(
                div()
                    .id(SharedString::from(format!("accent-{}", a.label())))
                    .w(px(46.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .tooltip(kit::tip(a.label()))
                    .child(
                        div()
                            .size(px(38.))
                            .rounded_full()
                            .p(px(3.))
                            .border_2()
                            .border_color(if on { t.foreground } else { gpui::transparent_black() })
                            .child(div().size_full().rounded_full().bg(fill).flex().items_center().justify_center().when(on, |d| d.child(icon("check", 16., ink)))),
                    )
                    .child(div().text_size(px(12.)).text_color(if on { t.foreground } else { t.muted_fg }).child(a.label()))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        set_accent(a, Some(window), cx);
                        cx.notify();
                    })),
            );
        }
        let accent_card = kit::card(t).px(px(16.)).py(px(14.)).flex().flex_col().gap(px(12.)).child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child("Accent")).child(swatches);
        let info = self.ws.upgrade().map(|w| w.read(cx).info.clone()).unwrap_or_default();
        let sw = |id: &'static str, on: bool, key: &'static str, me: WeakEntity<Workspace>| {
            Switch::new(id).checked(on).on_click(move |v: &bool, _, cx| {
                let v = *v;
                let _ = me.update(cx, |w, cx| w.set_setting(key, v, cx));
            })
        };
        let me = self.ws.clone();
        vec![
            heading("Appearance", None, t).into_any_element(),
            grid.into_any_element(),
            accent_card.into_any_element(),
            rows_card(
                vec![
                    row("Reduce motion", desc("Still spinners, no transitions."), None, sw("s-reduce", info.prefs.reduce_motion, "reduceMotion", me.clone()), true, t),
                    row("Show how long each step took", desc("Durations on finished tool calls in transcripts."), None, sw("s-dur", info.prefs.show_turn_duration, "showTurnDuration", me.clone()), false, t),
                    row("Notify when a run finishes", desc("When a run over 20s ends in the background."), None, sw("s-notify", info.prefs.notify_on_done, "notifyOnDone", me.clone()), false, t),
                ],
                t,
            )
            .into_any_element(),
        ]
    }

    fn team(&mut self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(ws) = self.ws.upgrade() else { return vec![] };
        let (agents, lead): (Vec<_>, Option<String>) = {
            let w = ws.read(cx);
            (w.s.ordered().cloned().collect(), w.s.lead_id.clone())
        };
        let mut list = div().flex().flex_col();
        for (i, a) in agents.iter().enumerate() {
            let is_lead = lead.as_deref() == Some(&a.id);
            let id = a.id.clone();
            let mut tools = div().mt(px(8.)).flex().flex_wrap().gap(px(4.));
            let has_tools = a.cfg.allowed_tools.as_ref().is_some_and(|x| !x.is_empty());
            for tool in a.cfg.allowed_tools.clone().unwrap_or_default() {
                tools = tools.child(div().h(px(20.)).px(px(6.)).flex().items_center().rounded(px(6.)).bg(t.secondary).font_family(MONO).text_size(px(10.)).child(tool));
            }
            list = list.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(14.))
                    .px(px(20.))
                    .py(px(16.))
                    .when(i > 0, |d| d.border_t_1().border_color(t.border))
                    .child(kit::avatar(a.index, 36., false, is_lead, None, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().flex().items_center().gap(px(8.)).child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(a.cfg.role.clone())).when(is_lead, |d| d.child(kit::dot_chip("Lead", t.warning, t))).child(div().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(a.id.clone())))
                            .child(div().font_family(MONO).text_size(px(12.)).text_color(t.muted_fg).child(format!("{}/{}{}", a.cfg.provider, a.cfg.model, a.cfg.base_url.as_ref().map(|u| format!(" · {u}")).unwrap_or_default())))
                            .child(div().mt(px(6.)).text_size(px(12.)).line_height(px(18.)).text_color(t.muted_fg).line_clamp(2).child(a.cfg.system_prompt.clone()))
                            .when(has_tools, |d| d.child(tools)),
                    )
                    .child(Button::new(SharedString::from(format!("team-model-{}", a.id))).outline().small().icon(ic("repeat")).label("Model").on_click(cx.listener(move |v, _, window, cx| {
                        let id = id.clone();
                        let handle = window.window_handle();
                        let _ = v.ws.update(cx, move |w, cx| {
                            w.focus_agent(Some(id), cx);
                            let me = cx.entity().downgrade();
                            let _ = handle.update(cx, move |_, window, cx| {
                                let _ = me.update(cx, |w, cx| super::palette::open_model_picker(w, window, cx));
                            });
                        });
                    }))),
            );
        }
        let app = ws.read(cx).app.clone();
        vec![
            heading("Team", None, t).into_any_element(),
            kit::card(t).overflow_hidden().child(list).into_any_element(),
            kit::card(t)
                .flex()
                .items_center()
                .gap(px(16.))
                .px(px(20.))
                .py(px(16.))
                .child(div().size(px(36.)).rounded(px(R_LG - 2.)).bg(tint(t.primary, 12.)).flex().items_center().justify_center().child(icon("users", 16., t.primary)))
                .child(div().flex_1().child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child("Build a new team")).child(div().text_size(px(12.)).text_color(t.muted_fg).child("Pick providers, models and roles again.")))
                .child(Button::new("rebuild-team").primary().label("Rebuild team").on_click(move |_, window, cx| {
                    let _ = app.update(cx, |a, cx| a.rebuild_team(window, cx));
                }))
                .into_any_element(),
        ]
    }

    fn providers_section(&mut self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let q = self.filter.read(cx).value().to_lowercase();
        let body: AnyElement = match &self.providers {
            None => div().flex().justify_center().py(px(40.)).child(kit::spinner("prov-load", t.muted_fg, cx)).into_any_element(),
            Some(p) => {
                let mut all: Vec<(String, String, &str)> = Vec::new();
                for (cat, rows) in [("byok", &p.byok), ("local", &p.local), ("login", &p.login)] {
                    for r in rows {
                        all.push((r.id.clone(), r.label.clone(), cat));
                    }
                }
                all.retain(|(id, label, _)| q.is_empty() || format!("{label} {id}").to_lowercase().contains(&q));
                let has = |id: &str| self.creds.iter().any(|c| c.provider == id);
                all.sort_by_key(|(id, _, _)| !has(id));
                let mut list = div().flex().flex_col();
                for (i, (id, label, cat)) in all.into_iter().enumerate() {
                    let c = self.creds.iter().find(|c| c.provider == id).cloned();
                    let (i1, l1, i2, l2) = (id.clone(), label.clone(), id.clone(), label.clone());
                    list = list.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .px(px(20.))
                            .py(px(12.))
                            .when(i > 0, |d| d.border_t_1().border_color(t.border))
                            .child(div().size(px(32.)).flex_none().rounded(px(R_LG - 2.)).flex().items_center().justify_center().when(c.is_some(), |d| d.bg(tint(t.success, 12.)).child(icon("check", 16., t.success))).when(c.is_none(), |d| d.bg(t.muted).child(icon("key", 16., t.muted_fg))))
                            .child(
                                div().flex_1().min_w_0().child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child(label.clone())).child(div().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(format!(
                                    "{id} · {}{}",
                                    match cat {
                                        "byok" => "API key",
                                        "local" => "local / compatible",
                                        _ => "sign-in",
                                    },
                                    c.as_ref()
                                        .map(|c| format!(
                                            " · {}",
                                            match c.kind.as_str() {
                                                "local" => "endpoint saved",
                                                "oauth" => "signed in",
                                                _ => "key saved",
                                            }
                                        ))
                                        .unwrap_or_default()
                                ))),
                            )
                            .when(c.is_some(), |d| d.child(Button::new(SharedString::from(format!("rm-{id}"))).ghost().small().icon(ic("trash")).tooltip(format!("Remove {label} credential")).on_click(cx.listener(move |v, _, _, cx| v.remove_cred(i1.clone(), l1.clone(), cx)))))
                            .child({
                                let b = Button::new(SharedString::from(format!("add-{id}"))).small();
                                let b = if c.is_some() { b.outline().label("Replace") } else { b.primary().icon(ic("add")).label("Add") };
                                b.on_click(cx.listener(move |v, _, window, cx| {
                                    v.editing = Some((i2.clone(), l2.clone()));
                                    v.key_input.update(cx, |k, cx| {
                                        k.set_value("", window, cx);
                                        k.focus(window, cx);
                                    });
                                    cx.notify();
                                }))
                            }),
                    );
                }
                list.into_any_element()
            }
        };
        vec![
            heading("Providers & keys", Some("Stored in your OS keychain, never in the project."), t).into_any_element(),
            Input::new(&self.filter).prefix(icon("search", 16., t.muted_fg)).into_any_element(),
            kit::card(t).overflow_hidden().child(body).into_any_element(),
        ]
    }

    fn key_dialog(&mut self, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, label) = self.editing.clone()?;
        let empty = self.key_input.read(cx).value().trim().is_empty();
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(div().id("key-scrim").absolute().inset_0().occlude().bg(t.scrim).on_click(cx.listener(|v, _, _, cx| {
                    v.editing = None;
                    cx.notify();
                })))
                .child(
                    div()
                        .id("key-dialog")
                        .relative()
                        .w(px(448.))
                        .rounded(px(R_XL))
                        .border_1()
                        .border_color(t.border)
                        .bg(t.popover)
                        .shadow_2xl()
                        .p(px(24.))
                        .flex()
                        .flex_col()
                        .gap(px(16.))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(div().child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(format!("{label} key"))).child(div().mt(px(4.)).text_size(px(13.)).text_color(t.muted_fg).child("Paste an API key, or a base URL (http://…) for a local or OpenAI-compatible server.")))
                        .child(div().font_family(MONO).child(Input::new(&self.key_input)))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(8.))
                                .child(Button::new("key-cancel").ghost().label("Cancel").on_click(cx.listener(|v, _, _, cx| {
                                    v.editing = None;
                                    cx.notify();
                                })))
                                .child(Button::new("key-save").primary().icon(if self.key_busy { ic("loader") } else { ic("check") }).label("Save").disabled(empty || self.key_busy).on_click(cx.listener(|v, _, window, cx| v.save_key(window, cx)))),
                        )
                        .with_animation("key-in", Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()), |d, p| d.opacity(p).mt(px((1. - p) * 8.))),
                )
                .into_any_element(),
        )
    }

    fn web_section(&mut self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let state: AnyElement = match self.web {
            None => kit::spinner("web-load", t.muted_fg, cx),
            Some((true, _)) => tone_badge("On", Some("check"), t.success, t).into_any_element(),
            Some(_) => div().h(px(22.)).px(px(8.)).flex().items_center().rounded(px(6.)).border_1().border_color(t.border).text_size(px(12.)).text_color(t.muted_fg).child("Off").into_any_element(),
        };
        let saved = self.web.is_some_and(|w| w.1);
        let empty = self.web_key.read(cx).value().trim().is_empty();
        let link = div()
            .id("tavily-link")
            .flex()
            .items_center()
            .gap(px(3.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.primary)
            .cursor_pointer()
            .child("app.tavily.com")
            .child(icon("external-link", 12., t.primary))
            .on_click(|_, _, cx| cx.open_url("https://app.tavily.com"));
        vec![
            heading("Web search", Some("Every web call asks you first, even with auto-approve on."), t).into_any_element(),
            rows_card(
                vec![
                    row("Read pages and look things up", desc("web_fetch reads a page as text; lookup checks npm, PyPI, crates.io, Go, GitHub, Stack Overflow and Wikipedia. No account needed."), Some("globe"), tone_badge("Always on", None, t.success, t), true, t),
                    row("Search the web", desc("Through Tavily. The free plan is 1,000 searches a month and asks for no card, so it can never charge you; past that, searches stop until the month resets."), Some("search"), state, false, t),
                ],
                t,
            )
            .into_any_element(),
            kit::card(t)
                .flex()
                .flex_col()
                .gap(px(16.))
                .p(px(20.))
                .child(div().child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(if saved { "Replace the Tavily key" } else { "Turn on web search" })).child(div().mt(px(2.)).flex().flex_wrap().items_center().gap_x(px(4.)).text_size(px(12.5)).text_color(t.muted_fg).child("Get a free key at").child(link).child(", then paste it here. niti checks it with one search before saving it with your other keys.")))
                .child(div().flex().gap(px(8.)).child(div().flex_1().font_family(MONO).child(Input::new(&self.web_key))).child(Button::new("web-save").primary().icon(if self.web_busy { ic("loader") } else { ic("check") }).label("Test and save").disabled(empty || self.web_busy).on_click(cx.listener(|v, _, window, cx| v.save_web(window, cx)))))
                .when_some(self.web_err.clone(), |d, e| d.child(div().text_size(px(12.)).text_color(t.destructive).child(e)))
                .when(saved, |d| {
                    d.child(div().flex().items_center().justify_between().child(div().text_size(px(12.)).text_color(t.muted_fg).child("A key is saved.")).child(Button::new("web-rm").ghost().small().icon(ic("trash")).label("Remove key").on_click(cx.listener(|v, _, _, cx| {
                        v.run(cx, |api| api.remove_web_search_key(), |s, r, cx| match r {
                            Ok(_) => {
                                s.toast(ToastKind::Success, "Tavily key removed", None, cx);
                                s.load(Section::Web, cx);
                            }
                            Err(e) => s.toast(ToastKind::Error, e.to_string(), None, cx),
                        });
                    }))))
                })
                .into_any_element(),
        ]
    }

    fn behaviour(&mut self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(ws) = self.ws.upgrade() else { return vec![] };
        let (auto, info) = {
            let w = ws.read(cx);
            (w.s.auto, w.info.clone())
        };
        let me = self.ws.clone();
        let sw = |id: &'static str, on: bool, key: &'static str| {
            let me = me.clone();
            Switch::new(id).checked(on).on_click(move |v: &bool, _, cx| {
                let v = *v;
                let _ = me.update(cx, |w, cx| w.set_setting(key, v, cx));
            })
        };
        let me2 = self.ws.clone();
        vec![
            heading("Agent behaviour", None, t).into_any_element(),
            rows_card(
                vec![
                    row(
                        "Auto-approve writes and shell",
                        desc("Risky commands and paths outside the project still ask."),
                        Some("shield-check"),
                        Switch::new("s-auto").checked(auto).on_click(move |v: &bool, _, cx| {
                            let v = *v;
                            let _ = me2.update(cx, |w, cx| w.set_auto(v, cx));
                        }),
                        true,
                        t,
                    ),
                    row("Auto-compact long contexts", desc("Summarise older turns when context fills up."), Some("rotate-ccw"), sw("s-compact", info.settings.auto_compact, "autoCompact"), false, t),
                    row("Thinking mode", desc("Reason before answering. Slower, more tokens."), Some("bot"), sw("s-think", info.settings.thinking_mode, "thinkingMode"), false, t),
                    row("Use project instructions", desc("Load AGENTS.md / CLAUDE.md into every agent."), Some("file-text"), sw("s-instr", info.prefs.project_instructions, "projectInstructions"), false, t),
                ],
                t,
            )
            .into_any_element(),
        ]
    }

    fn integrations(&mut self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let info = self.ws.upgrade().map(|w| w.read(cx).info.clone()).unwrap_or_default();
        let mut list = div().flex().flex_col();
        if info.mcp.is_empty() && info.lsp.is_empty() {
            list = list.child(div().px(px(20.)).py(px(24.)).text_size(px(12.)).text_color(t.muted_fg).child("None configured. Add mcpServers: or lsp: to .niti/agents.yaml."));
        }
        let badge = |s: &str| div().h(px(20.)).px(px(6.)).flex().items_center().rounded(px(6.)).bg(t.secondary).text_size(px(10.5)).child(s.to_string());
        let mut n = 0;
        for m in &info.mcp {
            list = list.child(div().flex().items_center().gap(px(12.)).px(px(20.)).py(px(12.)).when(n > 0, |d| d.border_t_1().border_color(t.border)).child(icon("plug", 16., t.muted_fg)).child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(m.name.clone())).child(badge("MCP")).child(div().ml_auto().text_size(px(12.)).text_color(t.muted_fg).child(format!("{} tools", m.tools))));
            n += 1;
        }
        for l in &info.lsp {
            list = list.child(div().flex().items_center().gap(px(12.)).px(px(20.)).py(px(12.)).when(n > 0, |d| d.border_t_1().border_color(t.border)).child(icon("cpu", 16., t.muted_fg)).child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(l.name.clone())).child(badge("LSP")).child(div().truncate().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(l.command.clone())).child(div().ml_auto().text_size(px(12.)).text_color(if l.running { t.success } else { t.muted_fg }).child(if l.running { "running" } else { "idle" })));
            n += 1;
        }
        let out = |name: &'static str, title: &str, d: &str, ic_name: &str, s: &Self, cx: &mut Context<Self>| {
            let body: AnyElement = match s.outputs.get(name) {
                None => kit::spinner(SharedString::from(format!("out-{name}")), t.muted_fg, cx),
                Some(text) => pre(&format!("out-{name}"), text.clone(), 256., t).into_any_element(),
            };
            titled_card(title, ic_name, d, body, None, t).into_any_element()
        };
        vec![
            heading("Integrations", None, t).into_any_element(),
            kit::card(t).overflow_hidden().child(div().border_b_1().border_color(t.border).px(px(20.)).py(px(16.)).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Connected servers")).child(list).into_any_element(),
            out("skills", "Skills", "Reusable instructions loaded from .niti/skills.", "scroll-text", self, cx),
            out("permissions", "Permissions", "The tool rules agents run under.", "shield-check", self, cx),
        ]
    }

    fn worktree_section(&mut self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let body: AnyElement = match &self.worktree {
            None => kit::spinner("wt-load", t.muted_fg, cx),
            Some(w) if !w.is_active() => kit::card(t)
                .flex()
                .items_center()
                .gap(px(16.))
                .px(px(20.))
                .py(px(20.))
                .child(div().size(px(40.)).flex_none().rounded(px(R_LG)).bg(t.muted).flex().items_center().justify_center().child(icon("git-branch", 20., t.muted_fg)))
                .child(div().flex().flex_wrap().items_center().gap_x(px(4.)).text_size(px(14.)).text_color(t.muted_fg).child("No worktree is active. Add").child(div().rounded(px(4.)).bg(t.muted).px(px(4.)).font_family(MONO).text_size(px(12.)).text_color(t.foreground).child("worktree: true")).child("to .niti/agents.yaml to isolate runs."))
                .into_any_element(),
            Some(w) => {
                let branch = w.branch.clone().unwrap_or_default();
                let b2 = branch.clone();
                let me = cx.entity().downgrade();
                let actions = div()
                    .flex()
                    .gap(px(8.))
                    .child(Button::new("wt-discard").outline().small().icon(ic("trash")).label("Discard").disabled(self.wt_busy).on_click(cx.listener(move |v, _, _, cx| {
                        let me = me.clone();
                        let b = b2.clone();
                        v.ws(cx, move |w, cx| {
                            w.ask(
                                Confirm {
                                    title: "Discard this worktree?".into(),
                                    description: format!("Every change the team made in {b} is thrown away. Your own working tree isn't touched.").into(),
                                    confirm: "Discard".into(),
                                    alt: None,
                                    destructive: true,
                                    on_answer: Box::new(move |a, _, _, cx| {
                                        if a == Answer::Confirm {
                                            let _ = me.update(cx, |v, cx| v.worktree_act(false, cx));
                                        }
                                    }),
                                },
                                cx,
                            )
                        });
                    })))
                    .child(Button::new("wt-merge").primary().small().icon(ic("git-merge")).label("Merge into my tree").disabled(self.wt_busy).on_click(cx.listener(|v, _, _, cx| v.worktree_act(true, cx))));
                kit::card(t)
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .p(px(20.))
                    .child(div().flex().items_start().gap(px(12.)).child(div().flex_1().min_w_0().child(div().flex().items_center().gap(px(8.)).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(icon("git-branch", 16., t.primary)).child(branch)).child(div().truncate().font_family(MONO).text_size(px(12.)).text_color(t.muted_fg).child(w.path.clone().unwrap_or_default()))).child(actions))
                    .child(pre("wt-diff", w.diff_stat.clone().filter(|s| !s.is_empty()).unwrap_or("No changes yet.".into()), 288., t).text_color(t.foreground))
                    .into_any_element()
            }
        };
        vec![heading("Worktree", Some("Each goal runs in its own git worktree until you merge it."), t).into_any_element(), body]
    }

    fn history(&mut self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let active = self.ws.upgrade().is_some_and(|w| w.read(cx).s.active);
        let n: u32 = self.rewind_n.read(cx).value().trim().parse().unwrap_or(0);
        let now = now_ms();
        let list: AnyElement = match &self.checkpoints {
            None => kit::spinner("cp-load", t.muted_fg, cx),
            Some(c) if c.is_empty() => div().min_h(px(128.)).child(kit::empty_state("undo", "No checkpoints yet", Some("Every agent write records one.".into()), true, t)).into_any_element(),
            Some(c) => {
                let root = self.ws.upgrade().map(|w| w.read(cx).core.root.display().to_string()).unwrap_or_default();
                let rel = |p: &str| p.strip_prefix(&root).map(|r| r.trim_start_matches('/').to_string()).unwrap_or(p.to_string());
                let mut l = div().id("cp-list").max_h(px(256.)).overflow_y_scroll().rounded(px(R_LG - 2.)).border_1().border_color(t.border);
                for (i, cp) in c.iter().enumerate() {
                    l = l.child(div().flex().items_center().gap(px(12.)).px(px(12.)).py(px(8.)).text_size(px(12.)).when(i > 0, |d| d.border_t_1().border_color(t.border)).child(div().w(px(24.)).text_right().text_color(t.muted_fg).child((i + 1).to_string())).child(div().flex_1().min_w_0().truncate().font_family(MONO).child(rel(&cp.path))).child(div().flex_none().text_color(t.muted_fg).child(fmt_ago(cp.created_at, now))));
                }
                l.into_any_element()
            }
        };
        let rewind = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(div().flex().items_center().gap(px(8.)).child(div().w(px(80.)).child(Input::new(&self.rewind_n))).child(Button::new("rewind").outline().icon(ic("undo")).label(format!("Rewind {} write{}", if n > 0 { n.to_string() } else { String::new() }, if n == 1 { "" } else { "s" })).disabled(active || n == 0).on_click(cx.listener(move |v, _, _, cx| v.slash(format!("/rewind {n}"), cx)))))
            .child(list);
        let branch_empty = self.branch.read(cx).value().trim().is_empty();
        let snapshot = div().flex().gap(px(8.)).child(div().w(px(320.)).font_family(MONO).child(Input::new(&self.branch))).child(Button::new("mk-branch").outline().icon(ic("git-branch")).label("Create branch").disabled(branch_empty).on_click(cx.listener(|v, _, window, cx| {
            let b = v.branch.read(cx).value().trim().to_string();
            v.slash(format!("/branch {b}"), cx);
            v.branch.update(cx, |i, cx| i.set_value("", window, cx));
        })));
        let me = cx.entity().downgrade();
        let rows = vec![
            row("Saved sessions", desc("Every agent conversation is stored in .niti/niti.db."), Some("history"), Button::new("h-sessions").outline().small().label("View").on_click(cx.listener(|v, _, _, cx| v.slash("/sessions".into(), cx))), true, t),
            row("Resume", desc("Run the last planned goal, or pick up an interrupted run."), Some("play"), Button::new("h-resume").outline().small().label("Resume").disabled(active).on_click(cx.listener(|v, _, _, cx| v.slash("/resume".into(), cx))), false, t),
            row("Export transcript", desc("Save as markdown in .niti/."), Some("download"), Button::new("h-export").outline().small().label("Export").on_click(cx.listener(|v, _, _, cx| v.slash("/export".into(), cx))), false, t),
            row(
                "Clear session",
                desc("Reset transcripts, tasks and usage. Files are untouched."),
                Some("eraser"),
                Button::new("h-clear").outline().small().label("Clear").disabled(active).on_click(cx.listener(move |v, _, _, cx| {
                    let me = me.clone();
                    v.ws(cx, move |w, cx| {
                        w.ask(
                            Confirm {
                                title: "Clear this session?".into(),
                                description: "Transcripts, the task board and usage reset. Your files and saved sessions stay.".into(),
                                confirm: "Clear".into(),
                                alt: None,
                                destructive: true,
                                on_answer: Box::new(move |a, _, _, cx| {
                                    if a == Answer::Confirm {
                                        let _ = me.update(cx, |v, cx| v.slash("/clear".into(), cx));
                                    }
                                }),
                            },
                            cx,
                        )
                    });
                })),
                false,
                t,
            ),
        ];
        vec![
            heading("History", None, t).into_any_element(),
            titled_card("Rewind", "undo", "Undo the last N agent writes. Not available during a run.", rewind, None, t).into_any_element(),
            titled_card("Snapshot to a branch", "git-branch", "Commit the working tree to a new branch without switching.", snapshot, None, t).into_any_element(),
            rows_card(rows, t).into_any_element(),
        ]
    }

    fn about(&mut self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(ws) = self.ws.upgrade() else { return vec![] };
        let (root, log) = {
            let w = ws.read(cx);
            (w.core.root.display().to_string(), w.core.log_path())
        };
        let home = std::env::var("HOME").unwrap_or_default();
        let shown_root = if !home.is_empty() && root.starts_with(&home) { format!("~{}", &root[home.len()..]) } else { short_path(&root) };
        let w1 = self.ws.clone();
        let w2 = self.ws.clone();
        let niti_dir = std::path::PathBuf::from(&root).join(".niti");
        vec![
            heading("About", None, t).into_any_element(),
            kit::card(t)
                .flex()
                .items_center()
                .gap(px(20.))
                .px(px(24.))
                .py(px(24.))
                .child(kit::wordmark(28., t))
                .child(div().w(px(1.)).h(px(40.)).bg(t.border))
                .child(div().text_size(px(14.)).child(div().flex().gap(px(4.)).child("niti app").child(div().font_family(MONO).child(env!("CARGO_PKG_VERSION")))).child(div().text_size(px(12.)).text_color(t.muted_fg).child("Rust · GPUI · niti-core")))
                .into_any_element(),
            rows_card(
                vec![
                    row(
                        "Engine",
                        Some(div().font_family(MONO).child(crate::core::process::core_label()).into_any_element()),
                        Some("cpu"),
                        Button::new("a-restart").outline().small().icon(ic("rotate-ccw")).label("Restart").on_click(move |_, window, cx| {
                            let _ = w1.update(cx, |w, cx| w.restart_core(window, cx));
                        }),
                        true,
                        t,
                    ),
                    row(
                        "Engine log",
                        desc(".niti/core.log · previous run in core.log.1"),
                        Some("scroll-text"),
                        Button::new("a-log").outline().small().label("View").on_click(move |_, _, cx| {
                            let text = std::fs::read_to_string(&log).unwrap_or_default();
                            let _ = w2.update(cx, |w, cx| w.show_output(".niti/core.log", if text.is_empty() { "(empty)".to_string() } else { text }, true, cx));
                        }),
                        false,
                        t,
                    ),
                    row("Project", Some(div().font_family(MONO).child(shown_root).into_any_element()), Some("folder-open"), Button::new("a-reveal").outline().small().label("Reveal .niti").on_click(move |_, _, cx| cx.reveal_path(&niti_dir)), false, t),
                    row("Help", desc("Commands, prefixes and shortcuts."), Some("info"), Button::new("a-help").outline().small().label("Open").on_click(cx.listener(|v, _, _, cx| v.slash("/help".into(), cx))), false, t),
                ],
                t,
            )
            .into_any_element(),
        ]
    }
}

pub fn render(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    view(ws, window, cx).into_any_element()
}

fn view(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyView {
    match ws.pages.get(&Page::Settings) {
        Some(v) => v.clone(),
        None => {
            let me = cx.entity().downgrade();
            let api = ws.api.clone();
            let v: AnyView = cx.new(|cx| SettingsView::new(me, api, window, cx)).into();
            ws.pages.insert(Page::Settings, v.clone());
            v
        }
    }
}

/// The palette's "Settings → <section>" items land here.
pub fn open_section(ws: &mut Workspace, s: Section, window: &mut Window, cx: &mut Context<Workspace>) {
    let v = view(ws, window, cx);
    if let Ok(e) = v.downcast::<SettingsView>() {
        e.update(cx, |v, cx| v.pick(s, cx));
    }
    ws.go(Page::Settings, cx);
}

/// Every section, for the tour.
pub fn sections() -> Vec<Section> {
    SECTIONS.iter().map(|s| s.0).collect()
}
