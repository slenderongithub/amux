//! The command palette (⌘K) and the model picker (⌘L), as in the Electron app
//! (niti-app/.../features/palette): pages, actions, agents, commands and projects in one list;
//! "history: " searches past prompts; the picker switches an agent's model.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::Sizable as _;

use super::app::{open_window, prefs, set_appearance};
use super::command::{CommandList, Item};
use super::kit::{self, ic};
use super::theme::{Appearance, R_LG, tokens};
use super::workspace::{LOCAL_COMMANDS, Mode, Page, Workspace};

const NEEDS_ARGS: &[&str] = &["branch", "debate", "model"];

pub struct PaletteUi {
    pub list: Entity<CommandList>,
    pub picker: Entity<CommandList>,
    pub picker_agent: Option<String>,
    fresh: bool,
    picker_ready: bool,
}

impl PaletteUi {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> PaletteUi {
        let me = cx.entity().downgrade();
        let list = cx.new(|cx| {
            let me = me.clone();
            CommandList::new(
                "Search pages, actions, agents, commands…",
                move |it, window, cx| {
                    let v = it.value.to_string();
                    let _ = me.update(cx, |w, cx| run(w, &v, window, cx));
                },
                window,
                cx,
            )
        });
        let me2 = cx.entity().downgrade();
        let picker = cx.new(|cx| {
            let me = me2.clone();
            CommandList::new(
                "Filter, or type provider/model…",
                move |it, window, cx| {
                    let v = it.value.to_string();
                    let _ = me.update(cx, |w, cx| pick_model(w, &v, window, cx));
                },
                window,
                cx,
            )
            .with_custom(|q| q.contains('/').then(|| Item::new("Custom", format!("model:{q}"), format!("Use {q}")).icon("sparkles", None).mono()))
        });
        PaletteUi { list, picker, picker_agent: None, fresh: false, picker_ready: false }
    }
}

/// Opens (or closes) the palette, optionally with a query ("history: ").
pub fn toggle(w: &mut Workspace, query: Option<&str>, window: &mut Window, cx: &mut Context<Workspace>) {
    if w.palette_open && query.is_none() {
        w.palette_open = false;
        window.focus(&w.focus_handle, cx);
        return cx.notify();
    }
    w.palette_open = true;
    w.model_picker_open = false;
    w.pal.fresh = true;
    let items = palette_items(w, cx);
    let q = query.unwrap_or("").to_string();
    w.pal.list.update(cx, |l, cx| {
        l.set_empty("Nothing matches.");
        l.set_items(items, cx);
        l.input.update(cx, |i, cx| i.set_value(q, window, cx));
        l.focus(window, cx);
    });
    cx.notify();
}

fn close(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    w.pal.fresh = false;
    w.pal.picker_ready = false;
    w.palette_open = false;
    w.model_picker_open = false;
    window.focus(&w.focus_handle, cx);
    cx.notify();
}

fn palette_items(w: &Workspace, cx: &App) -> Vec<Item> {
    let t = tokens(cx);
    let mut v = Vec::new();
    for (p, label, ic_name, k) in [
        (Page::Session, "Session", "messages", "⌘1"),
        (Page::Tasks, "Tasks", "list-todo", "⌘2"),
        (Page::Tokens, "Tokens", "coins", "⌘3"),
        (Page::Graph, "Graph", "waypoints", "⌘4"),
        (Page::Dashboard, "Dashboard", "layout-dashboard", "⌘5"),
        (Page::Models, "Models", "boxes", "⌘6"),
        (Page::Settings, "Settings", "settings", "⌘,"),
    ] {
        v.push(Item::new("Go to", format!("go:{p:?}"), label).icon(ic_name, None).detail(k).keywords("go"));
    }
    v.push(Item::new("Actions", "act:message", "Message the team").icon("send", None).keywords("new prompt message team"));
    if w.s.active {
        v.push(Item::new("Actions", "act:stop", "Stop the run").icon("square", None).detail("esc").keywords("stop interrupt cancel run"));
    }
    let n = w.s.approvals.len();
    if n > 0 {
        v.push(Item::new("Actions", "act:approvals", format!("Review {n} waiting approval{}", if n == 1 { "" } else { "s" })).icon("bell", None).keywords("approvals waiting review"));
    }
    let plan = w.mode == Mode::Plan;
    v.push(Item::new("Actions", "act:mode", format!("Switch to {} mode", if plan { "Build" } else { "Plan" })).icon(if plan { "hammer" } else { "list-checks" }, None).detail("⇧⇥").keywords("mode build plan toggle"));
    v.push(Item::new("Actions", "act:model", "Switch an agent's model").icon("repeat", None).detail("⌘L").keywords("model switch change"));
    v.push(Item::new("Actions", "act:theme", format!("Switch to {} theme", if t.dark { "light" } else { "dark" })).icon(if t.dark { "sun" } else { "moon" }, None).keywords("theme light dark toggle appearance"));
    v.push(Item::new("Actions", "act:files", format!("{} files", if w.context_pane { "Hide" } else { "Show" })).icon("folder-tree", None).keywords("files show hide pane"));
    v.push(Item::new("Actions", "act:sidebar", "Toggle sidebar").icon("panel-left-close", None).detail("⌘B").keywords("sidebar toggle collapse"));
    v.push(Item::new("Actions", "act:focus", "Focus mode").icon("maximize", None).detail("⌘.").keywords("focus mode zen"));
    v.push(Item::new("Actions", "act:history", "Search prompt history").icon("history", None).detail("⌘R").keywords("history prompts search"));
    v.push(Item::new("Actions", "act:shortcuts", "Keyboard shortcuts").icon("keyboard", None).detail("⌘/").keywords("shortcuts keyboard keys"));
    v.push(Item::new("Actions", "act:help", "Help").icon("info", None).keywords("help commands"));
    v.push(Item::new("Agents", "agent:", "All agents").icon("layout-grid", None).keywords("agent all overview"));
    for (i, a) in w.s.ordered().enumerate() {
        v.push(Item::new("Agents", format!("agent:{}", a.id), format!("{}  ·  {}", a.cfg.role, a.cfg.model)).icon("user", Some(t.agent(a.index))).detail(format!("⌥{}", i + 1)).keywords(format!("agent {} {}", a.id, a.cfg.model)));
    }
    let mut cmds: Vec<(String, String)> = LOCAL_COMMANDS.iter().map(|(n, d)| (n.to_string(), d.to_string())).collect();
    for c in &w.commands {
        if !cmds.iter().any(|(n, _)| n == &c.name) {
            cmds.push((c.name.clone(), c.description.clone()));
        }
    }
    for (n, d) in cmds {
        v.push(Item::new("Commands", format!("cmd:{n}"), format!("/{n}  —  {d}")).icon("slash", None).keywords(format!("/{n} {d}")));
    }
    v.push(Item::new("Project", "proj:open", "Open folder…").icon("folder-open", None).detail("⌘O").keywords("open folder project"));
    v.push(Item::new("Project", "proj:window", "New window").icon("app-window", None).keywords("new window"));
    for r in prefs(cx).recents.iter().filter(|r| r.root != w.s.root).take(5) {
        v.push(Item::new("Project", format!("recent:{}", r.root), r.name.clone()).icon("folder", None).detail(r.root.clone()).keywords("recent project"));
    }
    v.push(Item::new("Project", "proj:restart", "Restart niti-core").icon("rotate-cw", None).keywords("restart core engine"));
    v.push(Item::new("Project", "proj:close", "Close project").icon("folder-x", None).keywords("close project"));
    for h in w.history.iter().rev().take(50) {
        v.push(Item::new("History", format!("history:{h}"), h.clone()).icon("history", None).keywords("history:"));
    }
    v
}

fn run(w: &mut Workspace, v: &str, window: &mut Window, cx: &mut Context<Workspace>) {
    close(w, window, cx);
    let (kind, arg) = v.split_once(':').unwrap_or((v, ""));
    let arg = arg.to_string();
    match kind {
        "go" => {
            let p = match arg.as_str() {
                "Session" => Page::Session,
                "Tasks" => Page::Tasks,
                "Tokens" => Page::Tokens,
                "Graph" => Page::Graph,
                "Dashboard" => Page::Dashboard,
                "Models" => Page::Models,
                _ => Page::Settings,
            };
            w.go(p, cx);
        }
        "act" => match arg.as_str() {
            "message" => {
                w.go(Page::Session, cx);
                w.composer.update(cx, |c, cx| c.focus(window, cx));
            }
            "stop" => w.cancel(cx),
            "approvals" => w.show_approvals(cx),
            "mode" => {
                w.mode = if w.mode == Mode::Plan { Mode::Build } else { Mode::Plan };
                cx.notify();
            }
            "model" => open_model_picker(w, window, cx),
            "theme" => {
                let a = if tokens(cx).dark { Appearance::Light } else { Appearance::Dark };
                set_appearance(a, Some(window), cx);
            }
            "files" => w.toggle_context_pane(None, cx),
            "sidebar" => w.toggle_sidebar(cx),
            "focus" => {
                w.focus_mode = !w.focus_mode;
                cx.notify();
            }
            "history" => toggle(w, Some("history: "), window, cx),
            "shortcuts" => {
                w.shortcuts_open = true;
                cx.notify();
            }
            "help" => w.show_help(cx),
            _ => {}
        },
        "agent" => {
            w.go(Page::Session, cx);
            w.focus_agent((!arg.is_empty()).then_some(arg), cx);
        }
        "cmd" => {
            if NEEDS_ARGS.contains(&arg.as_str()) {
                w.go(Page::Session, cx);
                w.set_composer(&format!("/{arg} "), window, cx);
            } else {
                w.run_slash(&format!("/{arg}"), cx);
            }
        }
        "history" => {
            w.go(Page::Session, cx);
            w.set_composer(&arg, window, cx);
        }
        "recent" => open_window(Some(std::path::PathBuf::from(arg)), cx),
        "proj" => match arg.as_str() {
            "open" => {
                let app = w.app.clone();
                let _ = app.update(cx, |a, cx| a.pick_folder(window, cx));
            }
            "window" => open_window(None, cx),
            "restart" => w.restart_core(window, cx),
            "close" => w.close(cx),
            _ => {}
        },
        _ => {}
    }
}

pub fn render(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    if !w.pal.fresh {
        w.pal.fresh = true;
        let items = palette_items(w, cx);
        w.pal.list.update(cx, |l, cx| {
            l.set_items(items, cx);
            l.clear(window, cx);
            l.focus(window, cx);
        });
    }
    let t = tokens(cx).clone();
    div()
        .absolute()
        .inset_0()
        .child(div().id("pal-scrim").absolute().inset_0().bg(t.scrim).on_click(cx.listener(|w, _, window, cx| close(w, window, cx))))
        .child(
            div().absolute().top(relative(0.16)).left_0().right_0().flex().justify_center().child(
                div()
                    .id("palette")
                    .w(px(640.))
                    .max_w(relative(0.92))
                    .h(px(472.))
                    .rounded(px(R_LG + 2.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.popover)
                    .shadow_2xl()
                    .overflow_hidden()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(w.pal.list.clone())
                    .with_animation("pal-in", Animation::new(std::time::Duration::from_millis(140)).with_easing(ease_out_quint()), |d, p| d.opacity(p).mt(px((1.0 - p) * -8.))),
            ),
        )
        .into_any_element()
}

// --- the model picker ---------------------------------------------------------------------------

/// ⌘L (the TUI's carousel): pick the agent (skipped for a solo team), then any model from a
/// provider you have a key for, or type provider/model freely.
pub fn open_model_picker(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    w.model_picker_open = true;
    w.palette_open = false;
    w.pal.picker_ready = true;
    let agent = if w.s.order.len() == 1 { w.s.order.first().cloned() } else { w.focused_agent.clone().filter(|f| w.s.agents.contains_key(f)) };
    picker_stage(w, agent, window, cx);
}

fn picker_stage(w: &mut Workspace, agent: Option<String>, window: &mut Window, cx: &mut Context<Workspace>) {
    w.pal.picker_agent = agent.clone();
    match agent {
        None => {
            let items: Vec<Item> = w.s.ordered().map(|a| Item::new("", format!("agent:{}", a.id), a.cfg.role.clone()).icon("user", Some(tokens(cx).agent(a.index))).detail(format!("{}/{}", a.cfg.provider, a.cfg.model))).collect();
            w.pal.picker.update(cx, |l, cx| {
                l.set_items(items, cx);
                l.clear(window, cx);
                l.focus(window, cx);
            });
        }
        Some(id) => {
            w.pal.picker.update(cx, |l, cx| {
                l.clear(window, cx);
                l.set_loading(true, cx);
                l.set_empty("Press Enter to use it as typed.");
                l.focus(window, cx);
            });
            let current: Vec<String> = w.s.ordered().map(|a| a.cfg.provider.clone()).collect();
            let cur = w.s.agent(&id).map(|a| format!("{}/{}", a.cfg.provider, a.cfg.model)).unwrap_or_default();
            w.call(
                cx,
                move |api| {
                    let mut providers: Vec<String> = api.credentials().unwrap_or_default().into_iter().map(|c| c.provider).collect();
                    for p in current {
                        if !providers.contains(&p) {
                            providers.push(p);
                        }
                    }
                    Ok(providers.into_iter().map(|p| (p.clone(), api.models(&p).unwrap_or_default())).collect::<Vec<_>>())
                },
                move |w, r: anyhow::Result<Vec<(String, Vec<String>)>>, cx| {
                    let mut items = Vec::new();
                    for (p, models) in r.unwrap_or_default() {
                        for m in models {
                            let full = format!("{p}/{m}");
                            items.push(Item::new(p.clone(), format!("model:{full}"), m).mono().checked(full == cur).keywords(full));
                        }
                    }
                    w.pal.picker.update(cx, |l, cx| l.set_items(items, cx));
                },
            );
        }
    }
    cx.notify();
}

fn pick_model(w: &mut Workspace, v: &str, window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(id) = v.strip_prefix("agent:") {
        return picker_stage(w, Some(id.to_string()), window, cx);
    }
    let Some(pm) = v.strip_prefix("model:") else { return };
    let Some(agent) = w.pal.picker_agent.clone() else { return };
    let cur = w.s.agent(&agent).map(|a| format!("{}/{}", a.cfg.provider, a.cfg.model)).unwrap_or_default();
    if pm != cur {
        w.switch_model(agent, pm.to_string(), cx);
    }
    close(w, window, cx);
}

pub fn render_model_picker(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    if !w.pal.picker_ready {
        open_model_picker(w, window, cx);
    }
    let t = tokens(cx).clone();
    let a = w.pal.picker_agent.as_ref().and_then(|id| w.s.agent(id)).cloned();
    let multi = w.s.order.len() > 1;
    div()
        .absolute()
        .inset_0()
        .child(div().id("mp-scrim").absolute().inset_0().bg(t.scrim).on_click(cx.listener(|w, _, window, cx| close(w, window, cx))))
        .child(
            div().absolute().top(relative(0.16)).left_0().right_0().flex().justify_center().child(
                div()
                    .id("model-picker")
                    .w(px(560.))
                    .max_w(relative(0.92))
                    .h(px(480.))
                    .flex()
                    .flex_col()
                    .rounded(px(R_LG + 2.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.popover)
                    .shadow_2xl()
                    .overflow_hidden()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .border_b_1()
                            .border_color(t.border)
                            .px(px(16.))
                            .py(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .when(a.is_some() && multi, |d| {
                                        d.child(Button::new("mp-back").ghost().xsmall().icon(ic("arrow-left")).on_click(cx.listener(|w, _, window, cx| picker_stage(w, None, window, cx))))
                                    })
                                    .when_some(a.clone(), |d, a| d.child(kit::avatar(a.index, 20., false, false, None, cx)).child(format!("Model for {}", a.cfg.role)))
                                    .when(a.is_none(), |d| d.child("Switch a model — which agent?")),
                            )
                            .child(kit::muted(match &a {
                                Some(a) => format!("Now {}/{}. Takes effect on its next call.", a.cfg.provider, a.cfg.model),
                                None => "Each agent can run a different provider and model.".into(),
                            }, 12., &t)),
                    )
                    .child(div().flex_1().min_h_0().child(w.pal.picker.clone()))
                    .with_animation("mp-in", Animation::new(std::time::Duration::from_millis(140)).with_easing(ease_out_quint()), |d, p| d.opacity(p).mt(px((1.0 - p) * -8.))),
            ),
        )
        .into_any_element()
}
