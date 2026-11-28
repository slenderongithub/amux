//! The dashboard (niti-app/.../features/dashboard): run state up top, the agents' conversations
//! threaded by pair, then the agents, changed files and tasks; an inspector sheet per agent.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::text::TextView;
use gpui_component::{Disableable as _, Sizable as _};
use std::collections::HashSet;

use super::app::ToastKind;
use super::kit::{self, ic, icon};
use super::session::message_color;
use super::theme::{MONO, R_LG, R_XL, tint, tokens};
use super::workspace::{Page, Workspace};
use crate::core::types::{AgentMessage, TaskStatus, now_ms};
use crate::state::format::{fmt_cost, fmt_tokens};
use crate::state::humanize::fmt_dur;
use crate::state::reducer::{AgentStatus, FeedKind, ItemKind, ToolStatus, Touch};

const KINDS: &[&str] = &["all", "handoff", "question", "answer", "review", "artifact", "note", "broadcast"];

pub struct DashUi {
    pub inspect: Option<String>,
    thread: String,
    kind: String,
    msg: Entity<InputState>,
    open: HashSet<String>,
    ph: String,
    _sub: Subscription,
}

impl DashUi {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> DashUi {
        let msg = cx.new(|cx| InputState::new(window, cx));
        let sub = cx.subscribe_in(&msg, window, |w, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                send_msg(w, window, cx);
            }
            cx.notify();
        });
        DashUi { inspect: None, thread: "all".into(), kind: "all".into(), msg, open: HashSet::new(), ph: String::new(), _sub: sub }
    }
}

fn send_msg(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(id) = w.dash.inspect.clone() else { return };
    let text = w.dash.msg.read(cx).value().trim().to_string();
    if text.is_empty() {
        return;
    }
    let role = w.s.agent(&id).map(|a| a.cfg.role.clone()).unwrap_or(id.clone());
    w.dash.msg.update(cx, |m, cx| m.set_value("", window, cx));
    w.call(cx, move |api| api.message_agent(&id, &text), move |w, r, cx| match r {
        Ok(_) => w.toast(ToastKind::Success, format!("→ {role}"), Some("It reads it at its next step.".into()), cx),
        Err(e) => w.toast(ToastKind::Error, e.to_string(), None, cx),
    });
}

fn pair_key(m: &AgentMessage) -> String {
    if m.to == "*" {
        return "*".into();
    }
    let mut v = [m.from.clone(), m.to.clone()];
    v.sort();
    v.join("\0")
}

fn clock(ms: i64) -> String {
    let tt: libc::time_t = (ms / 1000) as libc::time_t;
    // SAFETY: localtime_r writes into our own zeroed `tm`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&tt, &mut tm) };
    format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
}

pub fn render(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let t = tokens(cx).clone();
    let s = &w.s;
    let c = s.task_counts();
    let total = s.totals.input_tokens + s.totals.output_tokens;
    let working = s.working().len();
    let changed: Vec<(String, Touch)> = {
        let mut v: Vec<(String, Touch)> = s.touched.iter().filter(|(_, k)| !matches!(k, Touch::Read)).map(|(p, k)| (p.clone(), *k)).collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    };
    let now = now_ms();
    let (run_ic, run_c, run_label) = if s.active {
        ("loader", t.info, "Running")
    } else if let Some(sm) = &s.summary {
        ("check-circle", if sm.ok { t.success } else { t.warning }, if sm.cancelled { "Cancelled" } else if sm.ok { "Done" } else { "Failures" })
    } else {
        ("circle-dashed", t.muted_fg, "Idle")
    };
    let run_sub = if s.active && s.run_started_at > 0 { format!("{} · {working} working", fmt_dur(now - s.run_started_at)) } else if let Some(sm) = &s.summary { format!("took {}", fmt_dur(sm.duration_ms)) } else { "waiting for a goal".into() };
    let _ = run_ic;
    let run_value = div().flex().items_center().gap(px(8.)).when(s.active, |d| d.child(kit::spinner("dash-run", t.info, cx))).child(div().text_color(run_c).child(run_label)).into_any_element();
    let tasks_value = div().flex().child(c.done.to_string()).child(div().text_color(t.muted_fg).child(format!("/{}", c.total))).into_any_element();
    let n_appr = s.approvals.len();
    let mut tiles = div().flex().gap(px(16.));
    tiles = tiles.child(kit::stat_tile("activity", "Run", run_value, Some(run_sub.into()), s.active.then_some(t.info), &t));
    let tasks_tile = kit::stat_tile_with("list-checks", "Tasks", tasks_value, kit::stack_bar("dash-tasks", &[(c.done as f64, t.success), (c.running as f64, t.info), (c.pending as f64, t.muted_fg.opacity(0.3)), (c.failed as f64, t.destructive)], 4., cx).into_any_element(), None, &t);
    tiles = tiles.child(tasks_tile);
    tiles = tiles.child(kit::stat_tile("zap", "Tokens", kit::rolling("dash-tok", total, fmt_tokens, cx), Some(format!("{} model calls", s.totals.calls).into()), None, &t));
    tiles = tiles.child(kit::stat_tile("coins", "Cost", div().child(fmt_cost(s.cost, s.cost_known)).into_any_element(), None, Some(t.success), &t));
    let appr_tile = kit::stat_tile("bell", "Waiting on you", div().when(n_appr > 0, |d| d.text_color(t.warning)).child(n_appr.to_string()).into_any_element(), None, (n_appr > 0).then_some(t.warning), &t)
        .when(n_appr > 0, |d| d.border_color(t.warning))
        .id("dash-appr")
        .when(n_appr > 0, |d| d.cursor_pointer().on_click(cx.listener(|w, _, _, cx| w.show_approvals(cx))));
    tiles = tiles.child(appr_tile);

    // Agents, as the main reference's providers card: who, on what, a status chip, and a strip
    // of their last steps (green done, red failed, blue running, grey writing) like uptime bars.
    let mut agents_list = div().flex().flex_col();
    let n_agents = s.order.len();
    for (k, a) in s.ordered().enumerate() {
        let id = a.id.clone();
        let (word, wc) = match a.status {
            AgentStatus::Idle => ("Idle", t.muted_fg),
            AgentStatus::Working => ("Working", t.info),
            AgentStatus::Done => ("Done", t.success),
            AgentStatus::Failed => ("Failed", t.destructive),
        };
        let mut steps: Vec<Hsla> = a
            .items
            .iter()
            .filter_map(|it| match &it.kind {
                ItemKind::Tool { status, .. } => Some(match status {
                    ToolStatus::Running => t.info,
                    ToolStatus::Fail => t.destructive,
                    _ => t.success,
                }),
                ItemKind::Shell { ok, .. } => Some(if *ok { t.success } else { t.destructive }),
                ItemKind::Diff { .. } => Some(t.success),
                ItemKind::Text { .. } => Some(t.muted_fg.opacity(0.35)),
                _ => None,
            })
            .collect();
        let keep = 36;
        if steps.len() > keep {
            steps.drain(..steps.len() - keep);
        }
        let mut strip = div().flex().gap(px(3.)).h(px(18.));
        for i in 0..keep {
            let c = steps.get(i).copied().unwrap_or(t.foreground.opacity(if t.dark { 0.06 } else { 0.05 }));
            strip = strip.child(div().flex_1().h_full().rounded(px(2.)).bg(c));
        }
        agents_list = agents_list.child(
            div()
                .id(SharedString::from(format!("dash-a-{}", a.id)))
                .flex()
                .flex_col()
                .gap(px(10.))
                .px(px(16.))
                .py(px(12.))
                .when(k + 1 < n_agents, |d| d.border_b_1().border_color(t.border))
                .cursor_pointer()
                .hover(|st| st.bg(t.muted.opacity(0.5)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(kit::avatar(a.index, 22., a.status == AgentStatus::Working, s.lead_id.as_deref() == Some(&a.id), None, cx))
                        .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(a.cfg.role.clone()))
                        .child(div().min_w_0().truncate().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(a.cfg.model.clone()))
                        .child(div().ml_auto().flex_none().font_family(MONO).text_size(px(11.5)).text_color(t.muted_fg).child(format!("{} tok", fmt_tokens(a.usage.input_tokens + a.usage.output_tokens))))
                        .child(kit::dot_chip(word, wc, &t)),
                )
                .child(strip)
                .when(a.status == AgentStatus::Working && !a.activity.is_empty(), |d| d.child(div().flex().items_center().gap(px(6.)).text_size(px(12.)).text_color(t.muted_fg).child(div().size(px(5.)).rounded_full().bg(t.info)).child(div().truncate().child(a.activity.clone()))))
                .on_click(cx.listener(move |w, _, _, cx| {
                    w.dash.inspect = Some(id.clone());
                    cx.notify();
                })),
        );
    }
    let agents_card = kit::section("Agents", None, None, None, div().id("dash-agents").size_full().overflow_y_scroll().child(agents_list), true, &t).flex_1().min_w_0().min_h(px(220.)).max_h(px(340.));

    let files_body: AnyElement = if changed.is_empty() {
        div().size_full().p(px(16.)).child(kit::empty_state("file-diff", "No files changed yet", Some("Files the agents create or edit appear here.".into()), true, &t)).into_any_element()
    } else {
        let mut col = div().flex().flex_col().gap(px(2.)).p(px(8.));
        for (p, k) in &changed {
            let path = p.clone();
            col = col.child(kit::row(SharedString::from(format!("dash-f-{p}")), &t).h(px(32.)).px(px(8.)).font_family(MONO).text_size(px(12.)).child(icon(if *k == Touch::Added { "file-plus" } else { "file-pen" }, 14., if *k == Touch::Added { t.success } else { t.warning })).child(div().truncate().child(p.clone())).on_click(cx.listener(move |w, _, _, cx| w.view_file(&path, cx))));
        }
        div().id("dash-files").size_full().overflow_y_scroll().child(col).into_any_element()
    };
    let files_card = kit::section("Changed files", Some(format!("{} file{} this session", changed.len(), if changed.len() == 1 { "" } else { "s" }).into()), None, None, files_body, true, &t).w(px(340.)).flex_none().min_h(px(220.)).max_h(px(340.));

    let tasks_body: AnyElement = if s.tasks.is_empty() {
        div().size_full().p(px(16.)).child(kit::empty_state("list-checks", "No plan yet", Some("The lead's tasks show up here.".into()), true, &t)).into_any_element()
    } else {
        let mut col = div().flex().flex_col().gap(px(4.)).p(px(12.));
        for task in &s.tasks {
            col = col.child(div().flex().min_w_0().items_start().gap(px(9.)).px(px(4.)).py(px(5.)).text_size(px(12.5)).line_height(px(18.)).child(div().mt(px(2.)).flex_none().child(super::session::task_icon(task.status, &t))).child(div().flex_1().min_w_0().when(task.status == TaskStatus::Done, |d| d.text_color(t.muted_fg)).child(task.description.clone())));
        }
        div().id("dash-tasks-list").size_full().overflow_y_scroll().child(col).into_any_element()
    };
    let board = Button::new("dash-board").ghost().small().label("Board").icon(ic("arrow-right")).on_click(cx.listener(|w, _, _, cx| w.go(Page::Tasks, cx)));
    let tasks_card = kit::section("Tasks", Some(if c.total > 0 { format!("{} of {} done", c.done, c.total) } else { "No plan yet".into() }.into()), None, Some(board.into_any_element()), tasks_body, true, &t).w(px(340.)).flex_none().h(px(380.));

    let (outer, inner) = kit::page("dash-page", true);
    let goal = (!s.goal.is_empty()).then(|| SharedString::from(format!("Goal: {}", s.goal)));
    let inner = inner
        .child(kit::page_header("Dashboard", goal, Some("target"), None, &t))
        .child(tiles)
        .child(div().flex().gap(px(14.)).child(agents_card).child(files_card))
        .child(div().flex().gap(px(14.)).child(conversations(w, cx).flex_1().min_w_0()).child(tasks_card));
    div().relative().size_full().child(outer.child(inner)).children(inspector(w, window, cx)).into_any_element()
}

fn conversations(w: &mut Workspace, cx: &mut Context<Workspace>) -> Div {
    let t = tokens(cx).clone();
    let s = &w.s;
    let feed = s.feed.clone();
    let name = |id: &str| -> String {
        match id {
            "*" => "Everyone".into(),
            "orchestrator" => "Orchestrator".into(),
            "user" => "You".into(),
            other => s.agent(other).map(|a| a.cfg.role.clone()).unwrap_or(other.to_string()),
        }
    };
    // Threads: one per pair, newest first.
    let mut threads: Vec<(String, String, String, usize, AgentMessage)> = Vec::new();
    for it in &feed {
        if let FeedKind::Message(m) = &it.kind {
            let k = pair_key(m);
            match threads.iter_mut().find(|x| x.0 == k) {
                Some(x) => {
                    x.3 += 1;
                    x.4 = m.clone();
                }
                None => {
                    let (a, b) = if k == "*" { (m.from.clone(), "*".to_string()) } else { let mut p = k.split('\0'); (p.next().unwrap_or("").to_string(), p.next().unwrap_or("").to_string()) };
                    threads.push((k, a, b, 1, m.clone()));
                }
            }
        }
    }
    threads.sort_by_key(|x| std::cmp::Reverse(x.4.time));
    let thread = w.dash.thread.clone();
    let kind = w.dash.kind.clone();
    let items: Vec<_> = feed
        .iter()
        .filter(|it| match &it.kind {
            FeedKind::Event { .. } => thread == "all" && kind == "all",
            FeedKind::Message(m) => (kind == "all" || m.kind == kind) && (thread == "all" || pair_key(m) == thread),
        })
        .cloned()
        .collect();
    let n_msgs = feed.iter().filter(|f| matches!(f.kind, FeedKind::Message(_))).count();

    let me = cx.entity().downgrade();
    let kind_label = if kind == "all" { "All kinds".to_string() } else { kind.clone() };
    let filter = Button::new("dash-kind").outline().small().w(px(160.)).label(kind_label).child(div().ml_auto().child(icon("chevron-down", 12., t.muted_fg))).dropdown_menu(move |menu, _, _| {
        let mut m = menu;
        for k in KINDS {
            let me = me.clone();
            let label = if *k == "all" { "All kinds".to_string() } else { k.to_string() };
            m = m.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                let _ = me.update(cx, |w, cx| {
                    w.dash.kind = k.to_string();
                    cx.notify();
                });
            }));
        }
        m
    });

    let body: AnyElement = if n_msgs == 0 && feed.is_empty() {
        div().h(px(320.)).p(px(20.)).child(kit::empty_state("messages", "No conversations yet", Some("Hand-offs, questions and reviews between agents appear here.".into()), false, &t)).into_any_element()
    } else {
        let thread_btn = |id: &str, active: bool, title: String, sub: String, count: usize, lead: AnyElement, cx: &mut Context<Workspace>| {
            let key = id.to_string();
            div()
                .id(SharedString::from(format!("thr-{id}")))
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(56.))
                .w_full()
                .min_w_0()
                .px(px(8.))
                .rounded(px(R_LG - 2.))
                .cursor_pointer()
                .when(active, |d| d.bg(t.muted))
                .when(!active, |d| d.hover(|s| s.bg(t.accent)))
                .child(lead)
                .child(div().flex().flex_col().flex_1().min_w_0().child(div().truncate().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(title)).child(div().truncate().text_size(px(11.)).text_color(t.muted_fg).child(sub)))
                .child(div().flex_none().rounded_full().bg(t.background).px(px(6.)).text_size(px(10.5)).text_color(t.muted_fg).child(count.to_string()))
                .on_click(cx.listener(move |w, _, _, cx| {
                    w.dash.thread = key.clone();
                    cx.notify();
                }))
        };
        let mut list = div().flex().flex_col().gap(px(4.)).p(px(8.));
        list = list.child(thread_btn("all", thread == "all", "All activity".into(), format!("{n_msgs} message{}", if n_msgs == 1 { "" } else { "s" }), feed.len(), div().size(px(36.)).rounded(px(R_LG - 2.)).bg(t.muted).flex().items_center().justify_center().child(icon("radio", 16., t.muted_fg)).into_any_element(), cx));
        for (k, a, b, count, last) in &threads {
            let ia = s.agent(a).map(|x| x.index);
            let ib = if b == "*" { None } else { s.agent(b).map(|x| x.index) };
            let pair = div()
                .relative()
                .flex_none()
                .size(px(36.))
                .child(div().absolute().left_0().top_0().child(match ia {
                    Some(i) => kit::avatar(i, 20., false, false, None, cx).into_any_element(),
                    None => div().size(px(20.)).rounded(px(6.)).bg(t.muted).into_any_element(),
                }))
                .child(div().absolute().right_0().bottom_0().rounded(px(6.)).border_2().border_color(t.card).child(match ib {
                    Some(i) => kit::avatar(i, 20., false, false, None, cx).into_any_element(),
                    None => div().size(px(20.)).rounded(px(6.)).bg(t.muted).flex().items_center().justify_center().text_size(px(9.)).text_color(t.muted_fg).child("all").into_any_element(),
                }));
            let title = if b == "*" { format!("{} → everyone", name(a)) } else { format!("{} ↔ {}", name(a), name(b)) };
            list = list.child(thread_btn(k, thread == *k, title, last.subject.clone(), *count, pair.into_any_element(), cx));
        }
        let mut stream = div().flex().flex_col().gap(px(12.));
        if items.is_empty() {
            stream = stream.child(div().h(px(200.)).child(kit::empty_state("messages", "Nothing in this thread for that filter", None, true, &t)));
        }
        for it in &items {
            match &it.kind {
                FeedKind::Event { text, .. } => {
                    stream = stream.child(div().flex().items_center().gap(px(12.)).text_size(px(11.)).text_color(t.muted_fg).child(div().h(px(1.)).flex_1().bg(t.border)).child(div().max_w(relative(0.7)).truncate().child(text.clone())).child(clock(it.time)).child(div().h(px(1.)).flex_1().bg(t.border)));
                }
                FeedKind::Message(m) => {
                    let from = s.agent(&m.from);
                    let color = message_color(&m.kind, &t);
                    let key = format!("msg-{}", it.id);
                    let open = w.dash.open.contains(&key);
                    let long = m.body.len() > 280 || m.body.lines().count() > 4;
                    let k2 = key.clone();
                    stream = stream.child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .child(match from {
                                Some(a) => kit::avatar(a.index, 28., false, false, None, cx).into_any_element(),
                                None => div().size(px(28.)).flex_none().rounded(px(R_LG - 2.)).bg(t.muted).into_any_element(),
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .flex()
                                            .min_w_0()
                                            .items_center()
                                            .gap(px(6.))
                                            .text_size(px(12.))
                                            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).text_color(from.map(|a| t.agent(a.index)).unwrap_or(t.foreground)).child(name(&m.from)))
                                            .child(div().text_color(t.muted_fg).child("→"))
                                            .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name(&m.to)))
                                            .child(div().h(px(20.)).px(px(6.)).flex().items_center().rounded(px(6.)).bg(tint(color, 14.)).text_size(px(10.5)).text_color(color).child(m.kind.clone()))
                                            .child(div().ml_auto().flex_none().text_size(px(10.5)).text_color(t.muted_fg).child(clock(m.time))),
                                    )
                                    .child(
                                        div()
                                            .mt(px(4.))
                                            .rounded(px(R_LG - 2.))
                                            .rounded_tl(px(3.))
                                            .border_1()
                                            .border_color(t.border)
                                            .bg(t.muted.opacity(0.3))
                                            .px(px(12.))
                                            .py(px(8.))
                                            .when(!m.subject.is_empty(), |d| d.child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(m.subject.clone())))
                                            .when(!m.body.is_empty() && m.body != m.subject, |d| d.child(div().mt(px(4.)).when(!open && long, |d| d.max_h(px(96.)).overflow_hidden()).child(TextView::markdown(SharedString::from(format!("{key}-md")), m.body.clone()).text_size(px(12.5)).text_color(t.muted_fg))))
                                            .when(long, |d| {
                                                d.child(Button::new(SharedString::from(format!("{key}-more"))).ghost().xsmall().icon(ic(if open { "chevron-up" } else { "chevron-down" })).label(if open { "Less" } else { "More" }).on_click(cx.listener(move |w, _, _, cx| {
                                                    if !w.dash.open.remove(&k2) {
                                                        w.dash.open.insert(k2.clone());
                                                    }
                                                    cx.notify();
                                                })))
                                            }),
                                    ),
                            ),
                    );
                }
            }
        }
        div()
            .h(px(320.))
            .flex()
            // The thread column only once agents have talked to each other.
            .when(!threads.is_empty(), |d| d.child(div().id("dash-threads").w(px(248.)).flex_none().border_r_1().border_color(t.border).overflow_y_scroll().child(list)))
            .child(div().id("dash-stream").flex_1().min_w_0().overflow_y_scroll().px(px(20.)).py(px(16.)).child(stream))
            .into_any_element()
    };
    kit::section("Conversations", None, Some("messages"), Some(filter.into_any_element()), body, true, &t)
}

fn inspector(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    set_placeholder(w, window, cx);
    let t = tokens(cx).clone();
    let id = w.dash.inspect.clone()?;
    let a = w.s.agent(&id)?.clone();
    let lead = w.s.lead_id.as_deref() == Some(&id);
    let working = a.status == AgentStatus::Working;
    let has_text = !w.dash.msg.read(cx).value().trim().is_empty();
    let (i1, i2) = (id.clone(), id.clone());
    let panel = super::session::agent_panel_pub(w, &id, cx);
    Some(
        div()
            .absolute()
            .inset_0()
            .child(div().id("insp-scrim").absolute().inset_0().occlude().bg(t.scrim).on_click(cx.listener(|w, _, _, cx| {
                w.dash.inspect = None;
                cx.notify();
            })))
            .child(
                div()
                    .id("inspector")
                    .absolute()
                    .top(px(8.))
                    .bottom(px(8.))
                    .right(px(8.))
                    .w(px(640.))
                    .max_w(relative(0.94))
                    .bg(t.background)
                    .rounded(px(R_XL))
                    .overflow_hidden()
                    .border_1()
                    .border_color(t.border)
                    .shadow_2xl()
                    .flex()
                    .flex_col()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .border_b_1()
                            .border_color(t.border)
                            .p(px(16.))
                            .child(kit::avatar(a.index, 48., working, lead, Some(a.status), cx))
                            .child(div().flex().flex_col().flex_1().min_w_0().child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(t.agent(a.index)).child(a.cfg.role.clone())).child(div().font_family(MONO).text_size(px(12.)).text_color(t.muted_fg).child(format!("{}/{}", a.cfg.provider, a.cfg.model))))
                            .child(Button::new("insp-close").ghost().small().icon(ic("x")).on_click(cx.listener(|w, _, _, cx| {
                                w.dash.inspect = None;
                                cx.notify();
                            }))),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .border_b_1()
                            .border_color(t.border)
                            .px(px(16.))
                            .py(px(10.))
                            .child(Button::new("insp-model").outline().small().icon(ic("repeat")).label("Switch model").on_click(cx.listener(move |w, _, window, cx| {
                                w.focus_agent(Some(i1.clone()), cx);
                                super::palette::open_model_picker(w, window, cx);
                            })))
                            .child(Button::new("insp-open").outline().small().icon(ic("arrow-right")).label("Open in session").on_click(cx.listener(move |w, _, _, cx| {
                                w.dash.inspect = None;
                                w.focus_agent(Some(i2.clone()), cx);
                                w.go(Page::Session, cx);
                            }))),
                    )
                    .child(div().flex_1().min_h_0().child(panel))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .border_t_1()
                            .border_color(t.border)
                            .p(px(12.))
                            .child(div().flex_1().child(Input::new(&w.dash.msg).disabled(!working)))
                            .child(Button::new("insp-send").primary().icon(ic("send")).disabled(!has_text || !working).on_click(cx.listener(|w, _, window, cx| send_msg(w, window, cx)))),
                    )
                    .with_animation(SharedString::from(format!("insp-{id}")), Animation::new(std::time::Duration::from_millis(200)).with_easing(ease_out_quint()), |d, p| d.right(px(-(1. - p) * 60.)).opacity(p)),
            )
            .into_any_element(),
    )
}

fn set_placeholder(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(a) = w.dash.inspect.as_ref().and_then(|id| w.s.agent(id)).cloned() {
        let ph = if a.status == AgentStatus::Working { format!("Message {} mid-task…", a.cfg.role) } else { format!("{} isn't working right now", a.cfg.role) };
        if ph != w.dash.ph {
            w.dash.ph = ph.clone();
            w.dash.msg.update(cx, |m, cx| m.set_placeholder(ph, window, cx));
        }
    }
}
