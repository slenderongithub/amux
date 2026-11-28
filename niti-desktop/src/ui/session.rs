//! The session page (niti-app/.../features/session and features/files): the agents rail, the
//! centre (every agent side by side, one agent, or a file, as tabs in one strip), the summary card,
//! the comm feed, the composer, and the project's files on the right.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonRounded, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState, Textarea};
use gpui_component::Disableable as _;
use gpui_component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_component::resizable::{h_resizable, resizable_panel};
use gpui_component::switch::Switch;
use gpui_component::text::TextView;
use gpui_component::Sizable as _;
use std::collections::{HashMap, HashSet};

use super::kit::{self, ic, icon};
use super::theme::{MONO, R_LG, R_SM, R_XL, Tokens, Tone, tint, tokens};
use super::workspace::{Mode, Target, Workspace};
use crate::core::types::*;
use crate::state::diff::{Row, RowKind, to_rows};
use crate::state::format::{fmt_cost, fmt_tokens, greeting};
use crate::state::humanize::{NoteTone, fmt_dur, group_label, past_verb, tool_dur, truncate};
use crate::state::reducer::{AgentStatus, AgentView, FeedKind, Item, ItemKind, RenderItem, Touch, ToolStatus, group_items};

const WINDOW: usize = 150;

/// What the session page keeps between frames.
pub struct SessionUi {
    pub file_filter: Entity<InputState>,
    pub only_touched: bool,
    pub expanded: HashSet<String>,
    pub files: Option<Vec<String>>,
    pub truncated: bool,
    files_epoch: Option<u64>,
    pub open: HashSet<String>,
    pub limits: HashMap<String, usize>,
    pub scrolls: HashMap<String, ScrollHandle>,
    pub follow: HashMap<String, bool>,
    pub seen: HashMap<String, usize>,
    pub summary_hidden: Option<i64>,
    pub menu_sel: usize,
    pub mention_files: Option<Vec<String>>,
    pub last_esc: i64,
    placeholder: String,
    _sub: Subscription,
}

impl SessionUi {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> SessionUi {
        let file_filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter files…"));
        let sub = cx.subscribe(&file_filter, |_, _, _: &InputEvent, cx| cx.notify());
        SessionUi {
            file_filter,
            only_touched: false,
            expanded: HashSet::new(),
            files: None,
            truncated: false,
            files_epoch: None,
            open: HashSet::new(),
            limits: HashMap::new(),
            scrolls: HashMap::new(),
            follow: HashMap::new(),
            seen: HashMap::new(),
            summary_hidden: None,
            menu_sel: 0,
            mention_files: None,
            last_esc: 0,
            placeholder: String::new(),
            _sub: sub,
        }
    }
}

fn toggle_open(w: &mut Workspace, key: &str) {
    if !w.sess.open.remove(key) {
        w.sess.open.insert(key.to_string());
    }
}

pub fn render(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let t = tokens(cx).clone();
    let show_rail = !ws.focus_mode;
    let show_context = ws.context_pane && !ws.focus_mode;
    ws.load_files(cx);

    let main = div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .min_h_0()
        .children(run_header(ws, cx))
        .child(div().flex_1().min_h_0().child(transcript_area(ws, window, cx)))
        .children(summary_card(ws, cx))
        .children(comm_feed(ws, cx))
        .child(composer(ws, window, cx))
        .when(!show_context && !ws.focus_mode, |d| {
            d.child(div().absolute().right(px(8.)).top(px(6.)).child(Button::new("show-files").ghost().xsmall().icon(ic("folder-tree")).tooltip("Show files").on_click(cx.listener(|w, _, _, cx| w.toggle_context_pane(Some(true), cx)))))
        });

    let mut group = h_resizable(SharedString::from(format!("session-{show_rail}-{show_context}")));
    if show_rail {
        group = group.child(resizable_panel().size(px(248.)).size_range(px(232.)..px(420.)).child(div().size_full().border_r_1().border_color(t.border).child(agents_rail(ws, cx))));
    }
    group = group.child(resizable_panel().child(main));
    if show_context {
        group = group.child(resizable_panel().size(px(280.)).size_range(px(240.)..px(560.)).child(context_pane(ws, cx)));
    }
    div().size_full().child(group).into_any_element()
}

/// The run's title row (the main reference's run page): the goal, a status chip, a meta row —
/// agents, tasks, tokens, cost, elapsed — and Stop while it runs.
fn run_header(ws: &mut Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let t = tokens(cx).clone();
    if ws.s.goal.is_empty() || ws.focus_mode {
        return None;
    }
    let active = ws.s.active;
    let sum = ws.s.summary.clone();
    let status: AnyElement = if active {
        kit::dot_chip("Running", t.info, &t).into_any_element()
    } else {
        match &sum {
            Some(s) if s.cancelled => kit::dot_chip("Cancelled", t.muted_fg, &t).into_any_element(),
            Some(s) if s.ok => kit::status_pill("Completed", "check", Tone::Success, &t).into_any_element(),
            Some(_) => kit::dot_chip("Finished with failures", t.warning, &t).into_any_element(),
            None => kit::dot_chip("Idle", t.muted_fg, &t).into_any_element(),
        }
    };
    let c = ws.s.task_counts();
    let total = ws.s.totals.input_tokens + ws.s.totals.output_tokens;
    let elapsed = if active && ws.s.run_started_at > 0 { Some(fmt_dur((now_ms() - ws.s.run_started_at).max(0))) } else { sum.as_ref().map(|s| fmt_dur(s.duration_ms)) };
    let mut meta: Vec<(String, SharedString)> = vec![("users".into(), format!("{} agents", ws.s.order.len()).into())];
    if c.total > 0 {
        meta.push(("list-checks".into(), format!("{}/{} tasks", c.done, c.total).into()));
    }
    meta.push(("coins".into(), format!("{} tokens", fmt_tokens(total)).into()));
    if ws.s.cost_known {
        meta.push(("wallet".into(), fmt_cost(ws.s.cost, true).into()));
    }
    if let Some(e) = elapsed {
        meta.push(("clock".into(), e.into()));
    }
    let actions = active.then(|| Button::new("run-stop").outline().small().icon(ic("square")).label("Stop").tooltip("Stop the run (esc)").on_click(cx.listener(|w, _, _, cx| w.cancel(cx))).into_any_element());
    Some(div().flex_none().px(px(24.)).pt(px(18.)).pb(px(14.)).border_b_1().border_color(t.border).child(kit::page_header_with(ws.s.goal.clone(), Some(status), meta, actions, &t).pb_0()).into_any_element())
}

// --- the agents rail -------------------------------------------------------------------------

fn section(title: impl Into<SharedString>, action: Option<AnyElement>, body: impl IntoElement, t: &Tokens) -> Div {
    div()
        .px(px(12.))
        .pb(px(16.))
        .child(div().flex().items_center().gap(px(8.)).h(px(32.)).px(px(4.)).child(div().flex_1().min_w_0().truncate().child(kit::eyebrow(title.into(), t))).children(action))
        .child(body)
}

fn agents_rail(ws: &mut Workspace, cx: &mut Context<Workspace>) -> impl IntoElement {
    let t = tokens(cx).clone();
    let c = ws.s.task_counts();
    let mut team = div().flex().flex_col().gap(px(4.));
    let agents: Vec<AgentView> = ws.s.ordered().cloned().collect();
    for a in &agents {
        let lead = ws.s.lead_id.as_deref() == Some(&a.id);
        let sel = ws.focused_agent.as_deref() == Some(&a.id);
        team = team.child(agent_row(a, lead, sel, cx));
    }
    let mut col = div().id("agents-rail").size_full().overflow_y_scroll().pt(px(12.)).child(section(format!("Team · {}", agents.len()), None, team, &t));

    if !ws.s.tasks.is_empty() {
        let mut list = div().flex().flex_col().gap(px(2.));
        for task in ws.s.tasks.iter().take(12) {
            let who = ws.s.agent(task.assigned_to.as_deref().or(task.role.as_deref()).unwrap_or(""));
            list = list.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(9.))
                    .rounded(px(R_SM))
                    .px(px(4.))
                    .py(px(5.))
                    .text_size(px(12.5))
                    .line_height(px(18.))
                    .child(div().mt(px(2.)).flex_none().child(task_icon(task.status, &t)))
                    .child(div().flex_1().min_w_0().when(task.status == TaskStatus::Done, |d| d.text_color(t.muted_fg)).child(task.description.clone()))
                    .when_some(who, |d, a| d.child(div().mt(px(1.)).flex_none().child(img(SharedString::from(format!("avatars/niti{}.png", a.index % 6 + 1))).size(px(14.))))),
            );
        }
        let pct = if c.total > 0 { c.done as f32 * 100.0 / c.total as f32 } else { 0.0 };
        let board = Button::new("rail-board").ghost().xsmall().label("Board").icon(ic("arrow-right")).on_click(cx.listener(|w, _, _, cx| w.go(super::workspace::Page::Tasks, cx)));
        col = col.child(section(format!("Tasks · {}/{}", c.done, c.total), Some(board.into_any_element()), div().child(div().mx(px(4.)).mb(px(8.)).child(kit::bar("rail-tasks", pct, 4., t.success, cx))).child(list), &t));
    }

    if !ws.info.mcp.is_empty() || !ws.info.lsp.is_empty() {
        let mut list = div().flex().flex_col().gap(px(4.)).px(px(4.)).text_size(px(12.));
        for l in &ws.info.lsp {
            list = list.child(div().flex().items_center().gap(px(8.)).child(div().size(px(6.)).rounded_full().bg(if l.running { t.success } else { t.muted_fg.opacity(0.4) })).child(icon("cpu", 12., t.muted_fg)).child(div().flex_1().min_w_0().truncate().child(l.name.clone())).child(div().text_size(px(10.5)).text_color(t.muted_fg).child("lsp")));
        }
        for m in &ws.info.mcp {
            list = list.child(div().flex().items_center().gap(px(8.)).child(div().size(px(6.)).rounded_full().bg(t.success)).child(icon("cpu", 12., t.muted_fg)).child(div().flex_1().min_w_0().truncate().child(m.name.clone())).child(div().text_size(px(10.5)).text_color(t.muted_fg).child(format!("{} tools", m.tools))));
        }
        col = col.child(section("Connected", None, list, &t));
    }
    col
}

pub fn task_glyph(s: TaskStatus, t: &Tokens) -> (&'static str, Hsla) {
    match s {
        TaskStatus::Done => ("●", t.success),
        TaskStatus::InProgress => ("◐", t.info),
        TaskStatus::Pending => ("○", t.muted_fg),
        TaskStatus::Failed => ("✖", t.destructive),
    }
}

/// A task's state as the reference's step circle: a check, a half, a dashed ring, a cross.
pub fn task_icon(s: TaskStatus, t: &Tokens) -> AnyElement {
    match s {
        TaskStatus::Done => icon("check-circle", 15., t.success).into_any_element(),
        TaskStatus::Failed => icon("x-circle", 15., t.destructive).into_any_element(),
        TaskStatus::InProgress => div().size(px(14.)).rounded_full().border_2().border_color(t.info).child(div().absolute().size(px(6.)).m(px(2.)).rounded_full().bg(t.info)).relative().into_any_element(),
        TaskStatus::Pending => div().size(px(14.)).rounded_full().border_1().border_dashed().border_color(t.muted_fg.opacity(0.6)).into_any_element(),
    }
}

fn agent_row(a: &AgentView, lead: bool, selected: bool, cx: &mut Context<Workspace>) -> impl IntoElement {
    let t = tokens(cx).clone();
    let color = t.agent(a.index);
    let ctx = a.ctx_pct() as f32;
    let id = a.id.clone();
    let (id1, id2, id3) = (a.id.clone(), a.id.clone(), a.id.clone());
    let working = a.status == AgentStatus::Working;
    let me = cx.entity().downgrade();
    let role = a.cfg.role.clone();
    div()
        .id(SharedString::from(format!("rail-{}", a.id)))
        .relative()
        .flex()
        .flex_col()
        .gap(px(8.))
        .w_full()
        .p(px(10.))
        .rounded(px(R_LG))
        .border_1()
        .border_color(if selected { t.border } else { transparent_black() })
        .when(selected, |d| d.bg(t.card).shadow(kit::soft_shadow(&t)))
        .when(!selected, |d| d.hover(|s| s.bg(t.muted.opacity(0.6))))
        .cursor_pointer()
        .when(selected, |d| d.child(div().absolute().left_0().top(px(12.)).bottom(px(12.)).w(px(3.)).rounded_full().bg(color)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .min_w_0()
                .child(kit::avatar(a.index, 28., working, lead, Some(a.status), cx))
                .child(div().flex().flex_col().flex_1().min_w_0().child(div().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).line_height(px(20.)).child(a.cfg.role.clone())).child(div().truncate().font_family(MONO).text_size(px(11.)).line_height(px(16.)).text_color(t.muted_fg).child(a.cfg.model.clone()))),
        )
        .when(working && !a.activity.is_empty(), |d| d.child(div().flex().items_center().gap(px(6.)).min_w_0().text_size(px(11.)).line_height(px(16.)).text_color(t.muted_fg).child(kit::spinner(SharedString::from(format!("rail-spin-{}", a.id)), t.primary, cx)).child(div().truncate().child(a.activity.clone()))))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .min_w_0()
                .child(div().flex_1().min_w_0().child(kit::bar(SharedString::from(format!("rail-ctx-{}", a.id)), ctx, 4., if ctx >= 80. { t.destructive } else if ctx >= 60. { t.warning } else { color }, cx)))
                .child(div().w(px(44.)).flex_none().text_right().font_family(MONO).text_size(px(10.5)).text_color(t.muted_fg).child(fmt_tokens(a.usage.input_tokens + a.usage.output_tokens))),
        )
        .on_click(cx.listener(move |w, _, _, cx| {
            let next = if w.focused_agent.as_deref() == Some(&id) { None } else { Some(id.clone()) };
            w.focus_agent(next, cx);
        }))
        .context_menu(move |menu, _, _| {
            let (m1, m2, m3, m4) = (me.clone(), me.clone(), me.clone(), me.clone());
            let (i1, i2, i3) = (id1.clone(), id2.clone(), id3.clone());
            menu.item(PopupMenuItem::new("Focus transcript").icon(ic("focus")).on_click(move |_, _, cx| {
                let _ = m1.update(cx, |w, cx| w.focus_agent(Some(i1.clone()), cx));
            }))
            .item(PopupMenuItem::new("Switch model…").icon(ic("repeat")).on_click(move |_, w, cx| {
                let _ = m2.update(cx, |ws, cx| {
                    ws.focus_agent(Some(i2.clone()), cx);
                    super::palette::open_model_picker(ws, w, cx);
                });
            }))
            .item(PopupMenuItem::new(format!("Message {role}")).icon(ic("message")).disabled(!working).on_click(move |_, w, cx| {
                let _ = m3.update(cx, |ws, cx| {
                    ws.focus_agent(Some(i3.clone()), cx);
                    ws.composer.update(cx, |c, cx| c.focus(w, cx));
                });
            }))
            .separator()
            .item(PopupMenuItem::new("Open dashboard").icon(ic("layout-dashboard")).on_click(move |_, _, cx| {
                let _ = m4.update(cx, |ws, cx| ws.go(super::workspace::Page::Dashboard, cx));
            }))
        })
}

// --- the centre --------------------------------------------------------------------------------

type CloseFn = Box<dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

fn tab(id: impl Into<ElementId>, active: bool, children: Vec<AnyElement>, on_close: Option<CloseFn>, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let t = tokens(cx).clone();
    let id: ElementId = id.into();
    let close_id = SharedString::from(format!("{id:?}-close"));
    let closable = on_close.is_some();
    div()
        .id(id)
        .group("tab")
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(32.))
        .pl(px(10.))
        .pr(px(if closable { 4. } else { 10. }))
        .rounded(px(R_SM - 2.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if active { t.foreground } else { t.muted_fg })
        .when(active, |d| d.bg(t.muted))
        .when(!active, |d| d.hover(|s| s.bg(t.muted.opacity(0.6)).text_color(t.foreground)))
        .cursor_pointer()
        .children(children)
        .when_some(on_close, |d, f| {
            d.child(
                div()
                    .id(close_id)
                    .size(px(22.))
                    .rounded(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!active, |d| d.invisible().group_hover("tab", |s| s.visible()))
                    .hover(|s| s.bg(t.accent))
                    .child(icon("x", 12., t.muted_fg))
                    .on_click(cx.listener(move |w, _, window, cx| {
                        cx.stop_propagation();
                        f(w, window, cx);
                    })),
            )
        })
        .when(active, |d| d.child(div().absolute().left(px(8.)).right(px(8.)).bottom(px(-7.)).h(px(2.)).rounded_full().bg(t.primary)))
}

fn transcript_area(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> impl IntoElement {
    let t = tokens(cx).clone();
    let order = ws.s.order.clone();
    let has_content = ws.s.active || !ws.s.goal.is_empty() || ws.s.ordered().any(|a| !a.items.is_empty());
    let shown = if ws.active_file.is_none() { ws.focused_agent.clone().filter(|f| ws.s.agents.contains_key(f)) } else { None };
    let show_strip = order.len() > 1 || !ws.open_files.is_empty();
    let all_active = ws.active_file.is_none() && shown.is_none();

    let mut strip = div().id("tabs").flex().flex_none().items_center().gap(px(4.)).h(px(44.)).px(px(12.)).border_b_1().border_color(t.border).overflow_x_scroll();
    if order.len() > 1 {
        strip = strip.child(tab("tab-all", all_active, vec![icon("layout-grid", 14., if all_active { t.foreground } else { t.muted_fg }).into_any_element(), div().child("All agents").into_any_element()], None, cx).on_click(cx.listener(|w, _, _, cx| w.focus_agent(None, cx))));
        for id in &order {
            let Some(a) = ws.s.agent(id).cloned() else { continue };
            let lead = ws.s.lead_id.as_deref() == Some(id);
            let on = ws.active_file.is_none() && shown.as_deref() == Some(id);
            let mut kids = vec![kit::avatar(a.index, 20., false, lead, None, cx).into_any_element(), div().child(a.cfg.role.clone()).into_any_element()];
            if a.status == AgentStatus::Working {
                kids.push(div().size(px(6.)).rounded_full().bg(t.info).into_any_element());
            }
            let fid = id.clone();
            strip = strip.child(tab(SharedString::from(format!("tab-{id}")), on, kids, None, cx).on_click(cx.listener(move |w, _, _, cx| w.focus_agent(Some(fid.clone()), cx))));
        }
    }
    if !ws.open_files.is_empty() && order.len() > 1 {
        strip = strip.child(div().mx(px(4.)).h(px(20.)).w(px(1.)).flex_none().bg(t.border));
    }
    for f in ws.open_files.clone() {
        let on = ws.active_file.as_deref() == Some(&f);
        let dirty = ws.editors.is_dirty(&f, cx);
        let name = f.rsplit('/').next().unwrap_or(&f).to_string();
        let mut kids = vec![icon("file-code", 14., t.muted_fg).into_any_element(), div().max_w(px(160.)).truncate().child(name).into_any_element()];
        if dirty {
            kids.push(div().size(px(6.)).rounded_full().bg(t.warning).into_any_element());
        }
        let (f1, f2) = (f.clone(), f.clone());
        let close: CloseFn = Box::new(move |w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| super::editor::close_tab(w, &f2, window, cx));
        strip = strip.child(tab(SharedString::from(format!("tab-f-{f}")), on, kids, Some(close), cx).tooltip(kit::tip(f.clone())).on_click(cx.listener(move |w, _, _, cx| w.view_file(&f1, cx))));
    }

    let body: AnyElement = if let Some(f) = ws.active_file.clone() {
        kit::fade_in(SharedString::from(format!("file-{f}")), div().absolute().inset_0().child(super::editor::render(ws, &f, window, cx)), cx)
    } else if !has_content {
        welcome(ws, cx).into_any_element()
    } else if let Some(id) = shown {
        let toggle = order.len() > 1;
        kit::fade_in(SharedString::from(format!("agent-{id}")), div().absolute().inset_0().child(agent_panel(ws, &id, false, toggle, true, cx)), cx)
    } else if order.len() == 1 {
        let id = order[0].clone();
        div().absolute().inset_0().child(agent_panel(ws, &id, false, false, false, cx)).into_any_element()
    } else {
        let cols = if order.len() <= 4 { 2 } else { 3 };
        let rows = order.len().div_ceil(cols);
        let mut grid = div().id("grid").absolute().inset_0().overflow_y_scroll().p(px(16.)).flex().flex_col().gap(px(16.));
        for r in 0..rows {
            let mut row = div().flex().gap(px(16.)).flex_1().min_h(px(if rows > 1 { 280. } else { 0. }));
            for c in 0..cols {
                match order.get(r * cols + c) {
                    Some(id) => {
                        let id = id.clone();
                        row = row.child(div().flex_1().min_w_0().min_h_0().child(agent_panel(ws, &id, true, true, false, cx)));
                    }
                    None => row = row.child(div().flex_1()),
                }
            }
            grid = grid.child(row);
        }
        kit::fade_in("grid-in", grid, cx)
    };
    div().size_full().flex().flex_col().min_h_0().when(show_strip, |d| d.child(strip)).child(div().relative().flex_1().min_h_0().child(body))
}

/// One agent's transcript, for the dashboard's inspector.
pub fn agent_panel_pub(ws: &mut Workspace, id: &str, cx: &mut Context<Workspace>) -> AnyElement {
    agent_panel(ws, id, false, false, true, cx)
}

fn agent_panel(ws: &mut Workspace, id: &str, compact: bool, can_toggle: bool, focused: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let t = tokens(cx).clone();
    let Some(a) = ws.s.agent(id).cloned() else { return div().into_any_element() };
    let lead = ws.s.lead_id.as_deref() == Some(id);
    let color = t.agent(a.index);
    let ctx = a.ctx_pct();
    let tokens_n = a.usage.input_tokens + a.usage.output_tokens;
    let scroll = ws.sess.scrolls.entry(id.to_string()).or_default().clone();
    // Follows the bottom while you're there; once you scroll up it holds still and counts.
    let at_bottom = {
        let off = scroll.offset();
        let max = scroll.max_offset();
        max.y <= px(1.) || -off.y >= max.y - px(48.)
    };
    let follow = *ws.sess.follow.get(id).unwrap_or(&true);
    if at_bottom != follow {
        ws.sess.follow.insert(id.to_string(), at_bottom);
    }
    let n_items = a.items.len();
    if at_bottom {
        scroll.scroll_to_bottom();
        ws.sess.seen.insert(id.to_string(), n_items);
    }
    let unseen = n_items.saturating_sub(*ws.sess.seen.get(id).unwrap_or(&n_items));
    let items = group_items(&a.items);
    let limit = *ws.sess.limits.get(id).unwrap_or(&WINDOW);
    let hidden = items.len().saturating_sub(limit);
    let mut body = div().flex().flex_col().min_h_full().when(!compact, |d| d.mx_auto().w_full().max_w(px(768.)));
    if let Some(todos) = &a.todos {
        body = body.child(div().mb(px(12.)).child(todo_list(id, todos, color, &t, cx)));
    }
    if hidden > 0 {
        let aid = id.to_string();
        body = body.child(div().mb(px(8.)).flex().justify_center().child(Button::new(SharedString::from(format!("earlier-{id}"))).ghost().small().icon(ic("chevron-up")).label(format!("Show {} earlier", hidden.min(WINDOW))).on_click(cx.listener(move |w, _, _, cx| {
            *w.sess.limits.entry(aid.clone()).or_insert(WINDOW) += WINDOW;
            cx.notify();
        }))));
    }
    if items.is_empty() && a.todos.is_none() {
        let working = a.status == AgentStatus::Working;
        body = body.child(kit::empty_state("hourglass", if working { "Thinking…" } else { "Waiting for work" }, (!working).then(|| SharedString::from(format!("{} picks up tasks the lead hands out.", a.cfg.role))), true, &t));
    } else {
        let rendered: Vec<AnyElement> = items.into_iter().skip(hidden).map(|it| item_view(ws, id, it, cx)).collect();
        body = body.children(rendered);
    }
    let (aid, aid2) = (id.to_string(), id.to_string());
    let sub = if a.status == AgentStatus::Working && !a.activity.is_empty() { a.activity.clone() } else { format!("{}/{}", a.cfg.provider, a.cfg.model) };
    let (status_word, status_color) = match a.status {
        AgentStatus::Idle => ("Idle", t.muted_fg),
        AgentStatus::Working => ("Working", t.info),
        AgentStatus::Done => ("Done", t.success),
        AgentStatus::Failed => ("Failed", t.destructive),
    };
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .min_h_0()
        .overflow_hidden()
        .when(compact, |d| d.rounded(px(R_XL)).border_1().border_color(t.border).bg(t.card).shadow(kit::soft_shadow(&t)))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(12.))
                .h(px(56.))
                .px(px(16.))
                .border_b_1()
                .border_color(t.border)
                .child(kit::avatar(a.index, if compact { 28. } else { 36. }, a.status == AgentStatus::Working, lead, Some(a.status), cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().min_w_0().truncate().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).line_height(px(20.)).child(a.cfg.role.clone()))
                        .child(if compact {
                            div().flex().items_center().gap(px(6.)).min_w_0().text_size(px(11.5)).line_height(px(16.)).text_color(t.muted_fg).child(div().flex_none().size(px(6.)).rounded_full().bg(status_color)).child(div().flex_none().text_color(status_color).child(status_word)).child(div().flex_none().child(format!("· {} tok", fmt_tokens(tokens_n)))).child(div().min_w_0().truncate().font_family(MONO).text_size(px(11.)).child(format!("· {sub}")))
                        } else {
                            div().truncate().font_family(MONO).text_size(px(11.)).line_height(px(16.)).text_color(t.muted_fg).child(sub)
                        }),
                )
                .when(!compact, |d| d.child(kit::dot_chip(status_word, status_color, &t).h(px(20.)).text_size(px(11.))))
                .when(!compact, |d| d.child(
                    div()
                        .id(SharedString::from(format!("ctx-{id}")))
                        .w(px(64.))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(px(4.))
                        .child(div().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(format!("{} tok", fmt_tokens(tokens_n))))
                        .child(kit::bar(SharedString::from(format!("panel-ctx-{id}")), ctx as f32, 4., if ctx >= 80. { t.destructive } else if ctx >= 60. { t.warning } else { color }, cx))
                        .tooltip(kit::tip(format!("Context {}% of {}", ctx.round(), fmt_tokens(a.ctx_limit)))),
                ))
                .when(can_toggle, |d| {
                    d.child(Button::new(SharedString::from(format!("toggle-{id}"))).ghost().small().icon(ic(if focused { "minimize" } else { "maximize" })).tooltip(if focused { "Back to all agents (esc)" } else { "Focus this agent" }).on_click(cx.listener(move |w, _, _, cx| {
                        let next = if focused { None } else { Some(aid.clone()) };
                        w.focus_agent(next, cx);
                    })))
                }),
        )
        .child(div().id(SharedString::from(format!("scroll-{id}"))).track_scroll(&scroll).flex_1().min_h_0().overflow_y_scroll().px(px(if compact { 16. } else { 24. })).py(px(if compact { 12. } else { 16. })).child(body))
        .when(!at_bottom, |d| {
            d.child(div().absolute().bottom(px(12.)).left_0().right_0().flex().justify_center().child(
                Button::new(SharedString::from(format!("jump-{id}"))).small().icon(ic("arrow-down")).label(if unseen > 0 { format!("{unseen} new below") } else { "Jump to latest".into() }).rounded(ButtonRounded::Large).on_click(cx.listener(move |w, _, _, cx| {
                    if let Some(h) = w.sess.scrolls.get(&aid2) {
                        h.scroll_to_bottom();
                    }
                    w.sess.follow.insert(aid2.clone(), true);
                    cx.notify();
                })),
            ))
        })
        .into_any_element()
}

fn todo_list(id: &str, todos: &[Todo], color: Hsla, t: &Tokens, cx: &App) -> Div {
    let done = todos.iter().filter(|x| x.status == "done").count();
    let mut list = div().flex().flex_col().gap(px(2.)).text_size(px(12.5));
    for td in todos {
        let (glyph, gc) = match td.status.as_str() {
            "done" => ("☑", t.success),
            "doing" => ("◼", t.primary),
            _ => ("☐", t.muted_fg.opacity(0.6)),
        };
        list = list.child(
            div()
                .flex()
                .gap(px(8.))
                .when(td.status == "done", |d| d.text_color(t.muted_fg).line_through())
                .when(td.status == "doing", |d| d.font_weight(FontWeight::MEDIUM))
                .child(div().font_family(MONO).text_color(gc).child(glyph))
                .child(div().min_w_0().child(td.text.clone())),
        );
    }
    let pct = if todos.is_empty() { 0.0 } else { done as f32 * 100.0 / todos.len() as f32 };
    div()
        .rounded(px(R_LG - 2.))
        .border_1()
        .border_color(t.border)
        .bg(t.muted.opacity(0.3))
        .px(px(12.))
        .py(px(8.))
        .child(div().mb(px(6.)).flex().items_center().gap(px(8.)).text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child(icon("list-checks", 14., t.muted_fg)).child("Plan").child(div().ml_auto().child(format!("{done}/{}", todos.len()))))
        .child(div().mb(px(8.)).child(kit::bar(SharedString::from(format!("todo-{id}")), pct, 4., color, cx)))
        .child(list)
}

fn verb_icon(verb: &str) -> &'static str {
    match verb {
        "Read" => "file-code",
        "Write" | "Edit" => "file-pen",
        "List" => "folder-tree",
        "Find" => "folder-search",
        "Search" => "search",
        "Run" => "terminal",
        "Check" => "shield-check",
        "Inspect" => "scan",
        "Remember" => "brain",
        "Recall" => "book",
        "Plan" => "list-checks",
        "Fetch" | "Search the web" | "Look up" => "globe",
        _ => "wrench",
    }
}

fn path_target(key: &str, target: &str, verb: &str, cx: &mut Context<Workspace>) -> AnyElement {
    let t = tokens(cx).clone();
    let is_path = matches!(verb, "Read" | "Write" | "Edit") && !target.is_empty() && !target.contains(' ');
    let base = div().min_w_0().truncate().font_family(MONO).text_size(px(12.)).text_color(t.foreground.opacity(0.9)).child(target.to_string());
    if !is_path {
        return base.into_any_element();
    }
    let p = target.trim_start_matches("./").to_string();
    base.id(SharedString::from(format!("path-{key}"))).cursor_pointer().hover(|s| s.underline()).on_click(cx.listener(move |w, _, _, cx| w.view_file(&p, cx))).into_any_element()
}

fn item_view(ws: &mut Workspace, agent: &str, it: RenderItem<'_>, cx: &mut Context<Workspace>) -> AnyElement {
    let t = tokens(cx).clone();
    match it {
        RenderItem::Group { id, verb, items, duration_ms } => {
            let key = format!("g-{agent}-{id}");
            let open = ws.sess.open.contains(&key);
            let k2 = key.clone();
            let mut col = div().flex().flex_col().child(
                div()
                    .id(SharedString::from(key.clone()))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .py(px(5.))
                    .px(px(6.))
                    .ml(px(-6.))
                    .rounded(px(R_SM))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.accent))
                    .child(div().w(px(16.)).flex().justify_center().child(icon("check-circle", 15., t.success)))
                    .child(icon(verb_icon(&verb), 14., t.muted_fg.opacity(0.8)))
                    .child(div().text_color(t.foreground).child(group_label(&verb, items.len(), "")))
                    .child(div().ml_auto().text_size(px(12.)).text_color(t.muted_fg).child(format!("{} · {} items", tool_dur(Some(duration_ms)), items.len())))
                    .child(icon(if open { "chevron-down" } else { "chevron-right" }, 12., t.muted_fg.opacity(0.7)))
                    .on_click(cx.listener(move |w, _, _, cx| {
                        toggle_open(w, &k2);
                        cx.notify();
                    })),
            );
            if open {
                let mut list = div().ml(px(34.)).border_l_1().border_color(t.border).pl(px(12.));
                for (k, i) in items.iter().enumerate() {
                    if let ItemKind::Tool { target, verb, outcome, .. } = &i.kind {
                        list = list.child(div().flex().items_center().gap(px(8.)).py(px(1.)).text_size(px(12.)).child(path_target(&format!("{key}-{k}"), target, verb, cx)).when_some(outcome.clone(), |d, o| d.child(div().truncate().text_size(px(11.)).text_color(t.muted_fg.opacity(0.7)).child(format!("· {o}")))));
                    }
                }
                col = col.child(list);
            }
            col.into_any_element()
        }
        RenderItem::One(item) => one(ws, agent, item, cx),
    }
}

fn one(ws: &mut Workspace, agent: &str, item: &Item, cx: &mut Context<Workspace>) -> AnyElement {
    let t = tokens(cx).clone();
    let key = |p: &str| format!("{p}-{agent}-{}", item.id);
    match &item.kind {
        ItemKind::Text { text, streaming } => {
            // While a reply streams in, plain text; formatted once it's final.
            let el: AnyElement = if *streaming {
                div()
                    .text_size(px(13.5))
                    .line_height(relative(1.6))
                    .text_color(t.foreground.opacity(0.95))
                    .child(text.clone())
                    .child(div().mt(px(2.)).w(px(7.)).h(px(15.)).rounded(px(1.)).bg(t.primary).with_animation(SharedString::from(key("caret")), Animation::new(std::time::Duration::from_millis(1000)).repeat(), |d, v| d.opacity(if v < 0.5 { 1.0 } else { 0.2 })))
                    .into_any_element()
            } else {
                TextView::markdown(SharedString::from(key("md")), text.clone()).selectable(true).text_size(px(13.5)).text_color(t.foreground.opacity(0.95)).into_any_element()
            };
            div().py(px(6.)).child(el).into_any_element()
        }
        ItemKind::Tool { verb, target, status, started_at, duration_ms, live, outcome, error, .. } => {
            let running = *status == ToolStatus::Running;
            let failed = *status == ToolStatus::Fail;
            let glyph: AnyElement = if running { kit::spinner(SharedString::from(key("spin")), t.info, cx) } else if failed { icon("x-circle", 15., t.destructive).into_any_element() } else { icon("check-circle", 15., t.success).into_any_element() };
            let time = if running { fmt_dur((now_ms() - started_at).max(0)) } else { tool_dur(*duration_ms) };
            div()
                .group(SharedString::from(key("tool")))
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .min_w_0()
                        .py(px(5.))
                        .text_size(px(13.))
                        .child(div().w(px(16.)).flex_none().flex().justify_center().child(glyph))
                        .child(icon(verb_icon(verb), 14., t.muted_fg.opacity(0.8)))
                        .child(div().flex_none().text_color(t.foreground).child(if running { verb.clone() } else { past_verb(verb) }))
                        .when(!target.is_empty(), |d| d.child(path_target(&key("path"), target, verb, cx)))
                        .when_some(outcome.clone().filter(|_| !running), |d, o| d.child(div().invisible().group_hover(SharedString::from(key("tool")), |s| s.visible()).truncate().text_size(px(11.5)).text_color(t.muted_fg.opacity(0.8)).child(format!("· {o}"))))
                        .child(div().ml_auto().flex_none().pl(px(8.)).text_size(px(12.)).text_color(if failed { t.destructive } else { t.muted_fg }).child(if failed { format!("Failed after {time}") } else { time })),
                )
                .when_some(live.clone().filter(|l| running && !l.is_empty()), |d, lines| {
                    let tail: Vec<String> = lines.iter().rev().take(4).rev().cloned().collect();
                    d.child(div().ml(px(24.)).mt(px(2.)).rounded(px(6.)).border_l_2().border_color(t.primary.opacity(0.3)).bg(t.muted.opacity(0.4)).px(px(10.)).py(px(4.)).font_family(MONO).text_size(px(11.)).line_height(relative(1.6)).text_color(t.muted_fg).children(tail.into_iter().map(|l| div().truncate().child(if l.is_empty() { " ".to_string() } else { l }))))
                })
                .when_some(error.clone().filter(|_| failed), |d, e| d.child(div().ml(px(24.)).mt(px(2.)).text_size(px(12.)).text_color(t.destructive.opacity(0.9)).child(e)))
                .into_any_element()
        }
        ItemKind::Shell { command, ok, duration_ms, outcome, body, lines, exit_code, .. } => {
            let k = key("shell");
            let open = ws.sess.open.contains(&k);
            let shown: Vec<String> = if open { body.clone() } else { body.iter().take(3).cloned().collect() };
            let hidden = (*lines as usize).max(body.len()).saturating_sub(shown.len());
            let k2 = k.clone();
            let (ok_c, ok_icon) = if *ok { (t.success, "check") } else { (t.destructive, "x") };
            div()
                .my(px(4.))
                .rounded(px(R_LG))
                .border_1()
                .border_color(if *ok { t.border } else { t.destructive.opacity(0.4) })
                .bg(t.card)
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .py(px(6.))
                        .border_b_1()
                        .border_color(t.border)
                        .text_size(px(12.5))
                        .child(icon("terminal", 14., t.muted_fg))
                        .child(div().flex_1().min_w_0().truncate().font_family(MONO).child(command.clone()))
                        .child(div().flex().items_center().gap(px(4.)).text_size(px(11.)).text_color(ok_c).child(icon(ok_icon, 12., ok_c)).child(match exit_code {
                            Some(c) => format!("exit {c}"),
                            None => if *ok { "ok".into() } else { "failed".into() },
                        }))
                        .child(div().text_size(px(11.)).text_color(t.muted_fg).child(tool_dur(Some(*duration_ms)))),
                )
                .when_some(outcome.clone(), |d, o| d.child(div().flex().items_center().gap(px(6.)).px(px(12.)).pt(px(6.)).text_size(px(12.)).text_color(if *ok { t.foreground.opacity(0.9) } else { t.destructive }).child(icon("arrow-right", 12., t.muted_fg)).child(o)))
                .when(!shown.is_empty(), |d| d.child(div().id(SharedString::from(format!("{k}-body"))).max_h(px(420.)).overflow_y_scroll().px(px(12.)).py(px(6.)).font_family(MONO).text_size(px(11.)).line_height(relative(1.6)).text_color(t.muted_fg).children(shown.into_iter().map(|l| div().whitespace_nowrap().child(if l.is_empty() { " ".to_string() } else { l })))))
                .when(hidden > 0 || open, |d| {
                    d.child(div().pl(px(6.)).pb(px(4.)).child(Button::new(SharedString::from(format!("{k}-more"))).ghost().xsmall().label(if open { "Show less".to_string() } else { format!("+{hidden} lines") }).on_click(cx.listener(move |w, _, _, cx| {
                        toggle_open(w, &k2);
                        cx.notify();
                    }))))
                })
                .into_any_element()
        }
        ItemKind::Diff { path, created, added, removed, hunks, more, .. } => {
            let k = key("diff");
            let p = path.clone();
            let rows = (!hunks.is_empty()).then(|| diff_rows(ws, &k, hunks, 12, *more, cx));
            div()
                .my(px(4.))
                .rounded(px(R_LG))
                .border_1()
                .border_color(t.border)
                .bg(t.card)
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .py(px(6.))
                        .border_b_1()
                        .border_color(t.border)
                        .text_size(px(12.5))
                        .child(icon(if *created { "file-plus" } else { "file-pen" }, 14., if *created { t.success } else { t.primary }))
                        .child(div().text_color(t.muted_fg).child(if *created { "Created" } else { "Updated" }))
                        .child(div().id(SharedString::from(format!("{k}-path"))).min_w_0().truncate().font_family(MONO).font_weight(FontWeight::MEDIUM).cursor_pointer().hover(|s| s.underline()).child(path.clone()).on_click(cx.listener(move |w, _, _, cx| w.view_file(&p, cx))))
                        .child(div().ml_auto().flex().gap(px(6.)).font_family(MONO).text_size(px(11.)).child(div().text_color(t.success).child(format!("+{added}"))).when(*removed > 0, |d| d.child(div().text_color(t.destructive).child(format!("−{removed}"))))),
                )
                .children(rows)
                .into_any_element()
        }
        ItemKind::Note { tone, text, key_error } => match tone {
            NoteTone::Thought => div().flex().gap(px(8.)).py(px(3.)).text_size(px(13.)).text_color(t.muted_fg).child(div().w(px(16.)).flex_none().flex().justify_center().pt(px(2.)).child(icon("brain", 13., t.muted_fg.opacity(0.7)))).child(div().flex_1().min_w_0().child(text.clone())).into_any_element(),
            NoteTone::Step => div().flex().items_center().gap(px(8.)).mt(px(6.)).py(px(3.)).text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(t.foreground).child(div().w(px(16.)).flex_none().flex().justify_center().child(div().size(px(7.)).rounded_full().border_1().border_color(t.primary).bg(tint(t.primary, 30.)))).child(div().flex_1().min_w_0().child(text.clone())).into_any_element(),
            NoteTone::Warning => div().my(px(4.)).flex().gap(px(8.)).rounded(px(R_LG)).border_1().border_color(tint(t.warning, 35.)).bg(tint(t.warning, 9.)).px(px(12.)).py(px(8.)).text_size(px(12.5)).text_color(t.warning).child(div().mt(px(1.)).flex_none().child(icon("triangle-alert", 14., t.warning))).child(div().flex_1().min_w_0().child(text.clone())).into_any_element(),
            NoteTone::Error => div()
                .my(px(4.))
                .flex()
                .items_start()
                .gap(px(8.))
                .rounded(px(R_LG))
                .border_1()
                .border_color(tint(t.destructive, 35.))
                .bg(tint(t.destructive, 9.))
                .px(px(12.))
                .py(px(8.))
                .text_size(px(12.5))
                .text_color(t.destructive)
                .child(div().mt(px(1.)).child(icon("x", 14., t.destructive)))
                .child(div().flex_1().min_w_0().child(text.clone()))
                .when(*key_error, |d| d.child(Button::new(SharedString::from(key("fixkey"))).outline().xsmall().icon(ic("key")).label("Change key").on_click(cx.listener(|w, _, _, cx| w.go(super::workspace::Page::Settings, cx)))))
                .into_any_element(),
            NoteTone::User => div().my(px(8.)).flex().justify_end().child(div().max_w(relative(0.8)).rounded(px(R_LG + 2.)).bg(t.muted).border_1().border_color(t.border).px(px(14.)).py(px(9.)).text_size(px(13.)).line_height(relative(1.5)).child(text.clone())).into_any_element(),
            NoteTone::Info => div().py(px(3.)).pl(px(24.)).text_size(px(12.5)).text_color(t.muted_fg).child(text.clone()).into_any_element(),
        },
        ItemKind::PlanDone { steps } => div().flex().items_center().gap(px(8.)).py(px(3.)).text_size(px(12.5)).text_color(t.success).child(div().w(px(16.)).flex().justify_center().child(icon("list-checks", 14., t.success))).child(format!("Plan complete · {steps}/{steps} steps")).into_any_element(),
        ItemKind::Checks { checks } => checks_card(ws, &key("checks"), checks, cx).into_any_element(),
    }
}

/// A file change as numbered, tinted rows; paired changes get their differing middle marked.
pub fn diff_rows(ws: &mut Workspace, key: &str, hunks: &[Hunk], fold: usize, more: i64, cx: &mut Context<Workspace>) -> Div {
    let t = tokens(cx).clone();
    let rows = to_rows(hunks);
    let open = ws.sess.open.contains(key);
    let shown: Vec<&Row> = if open || rows.len() <= fold + 2 { rows.iter().collect() } else { rows.iter().take(fold).collect() };
    let hidden = rows.len() - shown.len();
    let mut table = div().py(px(4.)).font_family(MONO).text_size(px(11.5)).line_height(relative(1.6));
    for r in shown {
        table = table.child(diff_row(r, &t));
    }
    let k2 = key.to_string();
    table.when(hidden > 0 || more > 0, |d| {
        let label = if open { if more > 0 { format!("{more} more lines not shown") } else { "Show less".into() } } else { format!("Show {} more lines", hidden as i64 + more) };
        d.child(div().ml(px(36.)).mt(px(2.)).child(Button::new(SharedString::from(format!("{key}-more"))).ghost().xsmall().icon(ic(if open { "chevron-up" } else { "chevron-down" })).label(label).disabled(hidden == 0 && !open).on_click(cx.listener(move |w, _, _, cx| {
            toggle_open(w, &k2);
            cx.notify();
        }))))
    })
}

pub fn diff_row(r: &Row, t: &Tokens) -> Div {
    if r.kind == RowKind::Gap {
        return div().px(px(12.)).text_color(t.muted_fg.opacity(0.5)).child("⋮");
    }
    let (bg, sign, sign_c, hi) = match r.kind {
        RowKind::Add => (tint(t.success, 10.), "+", t.success, tint(t.success, 30.)),
        RowKind::Del => (tint(t.destructive, 10.), "−", t.destructive, tint(t.destructive, 30.)),
        _ => (transparent_black(), "", t.muted_fg.opacity(0.4), transparent_black()),
    };
    let text_c = if r.kind == RowKind::Ctx { t.muted_fg } else { t.foreground };
    let body: AnyElement = match r.hi {
        Some((a, b)) => {
            let ch: Vec<char> = r.text.chars().collect();
            let (a, b) = (a.min(ch.len()), b.min(ch.len()));
            div().flex().child(ch[..a].iter().collect::<String>()).child(div().rounded(px(3.)).bg(hi).child(ch[a..b].iter().collect::<String>())).child(ch[b..].iter().collect::<String>()).into_any_element()
        }
        None => div().child(if r.text.is_empty() { " ".to_string() } else { r.text.clone() }).into_any_element(),
    };
    div()
        .flex()
        .bg(bg)
        .child(div().w(px(40.)).flex_none().pr(px(8.)).text_right().border_r_1().border_color(t.border.opacity(0.5)).text_color(t.muted_fg.opacity(0.6)).child(r.n.map(|n| n.to_string()).unwrap_or_default()))
        .child(div().w(px(20.)).flex_none().pl(px(6.)).text_color(sign_c).child(sign))
        .child(div().flex_1().min_w_0().pr(px(16.)).whitespace_nowrap().overflow_hidden().text_color(text_c).child(body))
}

fn checks_card(ws: &mut Workspace, key: &str, checks: &[AcceptCheck], cx: &mut Context<Workspace>) -> Div {
    let t = tokens(cx).clone();
    let mut failing: Vec<&AcceptCheck> = checks.iter().filter(|c| !c.ok).collect();
    failing.sort_by_key(|c| if c.grade == "must" { 0 } else { 1 });
    let passed: Vec<&AcceptCheck> = checks.iter().filter(|c| c.ok).collect();
    let ok = failing.is_empty();
    let open = ws.sess.open.contains(key) || ok;
    let mut body = div().flex().flex_col().gap(px(4.)).px(px(12.));
    for c in failing {
        let must = c.grade == "must";
        body = body.child(div().flex().gap(px(8.)).text_size(px(12.5)).child(div().mt(px(2.)).child(icon(if must { "x-circle" } else { "circle-alert" }, 14., if must { t.destructive } else { t.warning }))).child(div().min_w_0().child(div().font_weight(FontWeight::MEDIUM).child(c.name.clone())).when_some(c.detail.clone(), |d, det| d.child(div().text_color(t.muted_fg).child(det)))));
    }
    if !passed.is_empty() {
        if !ok {
            let k2 = key.to_string();
            body = body.child(div().id(SharedString::from(format!("{key}-passed"))).flex().items_center().gap(px(4.)).text_size(px(12.)).text_color(t.muted_fg).cursor_pointer().hover(|s| s.underline()).child(icon(if open { "chevron-down" } else { "chevron-right" }, 12., t.muted_fg)).child(format!("{} passed", passed.len())).on_click(cx.listener(move |w, _, _, cx| {
                toggle_open(w, &k2);
                cx.notify();
            })));
        }
        if open {
            for c in &passed {
                body = body.child(div().flex().items_center().gap(px(8.)).text_size(px(12.)).text_color(t.muted_fg).child(icon("check-circle", 14., t.success)).child(div().truncate().child(c.name.clone())));
            }
        }
    }
    div()
        .my(px(6.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .py(px(10.))
        .rounded(px(R_LG - 2.))
        .border_1()
        .border_color(t.border)
        .bg(t.card)
        .child(div().flex().items_center().gap(px(8.)).px(px(12.)).child(icon("shield-check", 14., if ok { t.success } else { t.warning })).child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(if ok { "niti checked the work — all clear" } else { "niti checked the work — not done yet" })).child(div().ml_auto().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(format!("{}/{} pass", passed.len(), checks.len()))))
        .child(body)
}

// --- under the transcript ----------------------------------------------------------------------

fn summary_card(ws: &mut Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let t = tokens(cx).clone();
    let run = ws.s.runs.last()?.clone();
    let sum = ws.s.summary.clone()?;
    if ws.s.active || ws.sess.summary_hidden == Some(run.at) {
        return None;
    }
    let (title, ic_name, color) = if sum.cancelled { ("Cancelled", "x-circle", t.muted_fg) } else if sum.ok { ("Done", "check-circle", t.success) } else { ("Finished with failures", "triangle-alert", t.warning) };
    let at = run.at;
    let mut files = div().flex().flex_col().gap(px(2.)).w(px(260.)).flex_none();
    if !sum.files.is_empty() {
        files = files.child(div().mb(px(4.)).flex().items_center().gap(px(6.)).text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child(icon("file-diff", 14., t.muted_fg)).child(format!("{} file{} changed", sum.files.len(), if sum.files.len() == 1 { "" } else { "s" })));
        for f in sum.files.iter().take(8) {
            let p = f.path.clone();
            files = files.child(kit::row(SharedString::from(format!("sum-{}", f.path)), &t).justify_between().gap(px(12.)).h(px(24.)).px(px(6.)).font_family(MONO).text_size(px(11.5)).child(div().truncate().child(f.path.clone())).child(div().flex().gap(px(4.)).flex_none().child(div().text_color(t.success).child(format!("+{}", f.added))).child(div().text_color(t.destructive).child(format!("−{}", f.removed)))).on_click(cx.listener(move |w, _, _, cx| w.view_file(&p, cx))));
        }
    }
    let mut next = div().flex().flex_wrap().items_center().gap(px(6.)).border_t_1().border_color(t.border).px(px(16.)).py(px(8.)).child(div().mr(px(4.)).text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child("Next"));
    for (i, n) in sum.next.iter().take(4).enumerate() {
        let text = n.clone();
        next = next.child(
            div()
                .id(("next", i))
                .flex()
                .items_center()
                .gap(px(4.))
                .h(px(24.))
                .max_w_full()
                .px(px(10.))
                .rounded(px(R_SM))
                .border_1()
                .border_color(t.border)
                .bg(t.card)
                .text_size(px(11.5))
                .cursor_pointer()
                .hover(|s| s.bg(t.accent))
                .child(div().truncate().child(n.clone()))
                .child(icon("arrow-right", 12., t.muted_fg))
                .on_click(cx.listener(move |w, _, window, cx| w.set_composer(&text, window, cx))),
        );
    }
    // The reference's model card: a status row, figures in columns, a stacked bar of each agent's
    // tokens with its legend; the summary and the changed files under it.
    let agents: Vec<AgentView> = ws.s.ordered().cloned().collect();
    let segs: Vec<(f64, Hsla)> = agents.iter().map(|a| (a.usage.input_tokens + a.usage.output_tokens, t.agent(a.index))).collect();
    let mut legend = div().flex().flex_wrap().gap_x(px(14.)).gap_y(px(4.));
    for a in &agents {
        legend = legend.child(kit::legend(t.agent(a.index), a.cfg.role.clone(), Some(fmt_tokens(a.usage.input_tokens + a.usage.output_tokens).into()), &t));
    }
    let stat = |label: &str, value: String, first: bool| {
        div().flex().flex_col().gap(px(3.)).flex_1().min_w_0().when(!first, |d| d.pl(px(16.)).border_l_1().border_color(t.border)).child(div().text_size(px(12.)).text_color(t.muted_fg).child(label.to_string())).child(div().truncate().text_size(px(17.)).font_weight(FontWeight::MEDIUM).child(value))
    };
    let status_el: AnyElement = if sum.cancelled { kit::dot_chip(title, color, &t).into_any_element() } else if sum.ok { kit::status_pill(title, "check", Tone::Success, &t).into_any_element() } else { kit::dot_chip(title, color, &t).into_any_element() };
    let _ = ic_name;
    let card = kit::card(&t)
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(16.))
                .pt(px(12.))
                .child(status_el)
                .child(div().text_size(px(12.)).text_color(t.muted_fg).child("Run summary"))
                .child(div().ml_auto().child(Button::new("sum-dismiss").ghost().xsmall().icon(ic("x")).on_click(cx.listener(move |w, _, _, cx| {
                    w.sess.summary_hidden = Some(at);
                    cx.notify();
                })))),
        )
        .child(
            div()
                .flex()
                .px(px(16.))
                .pt(px(12.))
                .child(stat("Time", fmt_dur(sum.duration_ms), true))
                .child(stat("Tokens", fmt_tokens(sum.tokens), false))
                .child(stat("Cost", fmt_cost(sum.cost, sum.cost_known), false))
                .child(stat("Files", sum.files.len().to_string(), false)),
        )
        .when(agents.len() > 1, |d| d.child(div().px(px(16.)).pt(px(12.)).flex().flex_col().gap(px(8.)).child(kit::stack_bar("sum-bar", &segs, 6., cx)).child(legend)))
        .child(
            div()
                .id("sum-body")
                .flex()
                .gap(px(16.))
                .max_h(px(200.))
                .overflow_y_scroll()
                .mt(px(12.))
                .border_t_1()
                .border_color(t.border)
                .px(px(16.))
                .py(px(12.))
                .when(!sum.summary.trim().is_empty(), |d| d.child(div().flex_1().min_w_0().child(TextView::markdown("sum-md", sum.summary.clone()).text_size(px(13.)).text_color(t.foreground))))
                .when(!sum.files.is_empty(), |d| d.child(files)),
        )
        .when(!sum.next.is_empty(), |d| d.child(next));
    Some(div().px(px(16.)).child(card).with_animation(SharedString::from(format!("sum-in-{at}")), Animation::new(std::time::Duration::from_millis(260)).with_easing(ease_out_quint()), |d, p| d.opacity(p).mt(px((1.0 - p) * 16.))).into_any_element())
}

pub fn message_color(kind: &str, t: &Tokens) -> Hsla {
    match kind {
        "question" => t.warning,
        "answer" => t.success,
        "handoff" | "artifact" => t.info,
        "review" => t.pink,
        "note" => t.agent(5),
        _ => t.primary,
    }
}

/// The last line of agent-to-agent traffic, ticking over above the composer.
fn comm_feed(ws: &mut Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let t = tokens(cx).clone();
    let last = ws.s.feed.last()?.clone();
    if !ws.s.active {
        return None;
    }
    let name = |id: &str| ws.s.agent(id).map(|a| a.cfg.role.clone()).unwrap_or(id.to_string());
    let line: Div = match &last.kind {
        FeedKind::Message(m) => div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().font_weight(FontWeight::MEDIUM).text_color(t.foreground.opacity(0.8)).child(name(&m.from)))
            .child(div().font_family(MONO).text_color(message_color(&m.kind, &t)).child(format!("─{}→", m.kind)))
            .child(div().font_weight(FontWeight::MEDIUM).text_color(t.foreground.opacity(0.8)).child(if m.to == "*" { "everyone".to_string() } else { name(&m.to) }))
            .child(div().truncate().child(truncate(&m.subject, 90))),
        FeedKind::Event { text, .. } => div().truncate().child(text.clone()),
    };
    Some(
        div()
            .h(px(24.))
            .overflow_hidden()
            .px(px(24.))
            .text_size(px(11.5))
            .text_color(t.muted_fg)
            .child(line.h(px(24.)).with_animation(SharedString::from(format!("feed-{}", last.id)), Animation::new(std::time::Duration::from_millis(220)).with_easing(ease_out_quint()), |d, p| d.mt(px((1.0 - p) * 14.)).opacity(p)))
            .into_any_element(),
    )
}

fn welcome(ws: &mut Workspace, cx: &mut Context<Workspace>) -> impl IntoElement {
    let t = tokens(cx).clone();
    let agents: Vec<AgentView> = ws.s.ordered().cloned().collect();
    let on_mac = agents.iter().filter(|a| a.cfg.provider == "local").count();
    let mut team = div().mb(px(24.)).flex().items_center().gap(px(10.));
    for (i, a) in agents.iter().enumerate() {
        if i > 0 {
            team = team.child(div().text_size(px(12.)).text_color(t.muted_fg.opacity(0.6)).child("⇄"));
        }
        team = team.child(kit::avatar(a.index, 48., false, ws.s.lead_id.as_deref() == Some(&a.id), None, cx));
    }
    let starters = [
        ("book", "Explain how this codebase is structured and where to start reading"),
        ("bug", "Find the most likely bug in this project and fix it"),
        ("check-check", "Add tests for the parts of this project that have none"),
        ("sparkles", "Suggest three improvements worth making, then make the first"),
    ];
    let mut rows = div().mt(px(32.)).w_full().flex().flex_col().gap(px(12.));
    for pair in starters.chunks(2) {
        let mut row = div().w_full().flex().gap(px(12.));
        for (ic_name, text) in pair {
            let tx = text.to_string();
            let i = starters.iter().position(|s| s.1 == *text).unwrap_or(0);
            row = row.child(
                div()
                    .id(("starter", i))
                    .group(SharedString::from(format!("starter-{i}")))
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .min_h(px(72.))
                    .flex()
                    .items_start()
                    .gap(px(12.))
                    .p(px(14.))
                    .rounded(px(R_LG + 2.))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.card)
                    .text_left()
                    .cursor_pointer()
                    .hover(|s| s.border_color(t.primary.opacity(0.35)))
                    .child(div().flex_none().size(px(28.)).rounded(px(R_SM)).bg(t.muted).flex().items_center().justify_center().group_hover(SharedString::from(format!("starter-{i}")), |s| s.bg(tint(t.primary, 12.))).child(icon(ic_name, 14., t.muted_fg)))
                    .child(div().flex_1().min_w_0().text_size(px(13.)).line_height(relative(1.4)).child(*text))
                    .on_click(cx.listener(move |w, _, window, cx| w.set_composer(&tx, window, cx)))
                    .with_animation(SharedString::from(format!("starter-in-{i}")), Animation::new(std::time::Duration::from_millis(240 + i as u64 * 40)).with_easing(ease_out_quint()), |d, p| d.opacity(p).mt(px((1.0 - p) * 6.))),
            );
        }
        rows = rows.child(row);
    }
    div().absolute().inset_0().flex().items_center().justify_center().p(px(32.)).child(
        div()
            .relative()
            .w_full()
            .max_w(px(672.))
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .child(team)
            .child(div().text_size(px(24.)).font_weight(FontWeight::SEMIBOLD).child(format!("{}.", greeting(local_hour()))))
            .child(div().mt(px(8.)).text_size(px(14.)).text_color(t.muted_fg).child(format!("{} agent{} ready · {} · tell the team what to do below", agents.len(), if agents.len() == 1 { "" } else { "s" }, if ws.s.auto { "auto-approve" } else { "manual approvals" })))
            .when(on_mac > 0, |d| {
                d.child(div().mt(px(8.)).flex().items_center().gap(px(6.)).rounded_full().border_1().border_color(t.border).bg(t.card.opacity(0.7)).px(px(10.)).py(px(2.)).text_size(px(11.5)).text_color(t.muted_fg).child(icon("cpu", 12., t.primary)).child(if on_mac == agents.len() { "Runs entirely on this Mac — private and offline".to_string() } else { format!("{on_mac} of {} run on this Mac", agents.len()) }))
            })
            .child(rows),
    )
}

pub fn local_hour() -> u32 {
    let secs = now_ms() / 1000;
    let tt: libc::time_t = secs as libc::time_t;
    // SAFETY: localtime_r writes into our own zeroed `tm`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&tt, &mut tm) };
    tm.tm_hour as u32
}

// --- the composer ------------------------------------------------------------------------------

enum Menu {
    Slash(String),
    Mention(String, usize),
}

fn menu_of(text: &str) -> Option<Menu> {
    if let Some(rest) = text.strip_prefix('/')
        && !rest.contains(char::is_whitespace) && !rest.contains('/') {
            return Some(Menu::Slash(rest.to_string()));
        }
    let re = regex::Regex::new(r"(^|\s)@([^\s@]*)$").expect("static regex");
    re.captures(text).map(|c| {
        let q = c.get(2).map(|m| m.as_str().to_string()).unwrap_or_default();
        Menu::Mention(q.clone(), text.len() - q.len() - 1)
    })
}

/// prefix > substring > subsequence: the TUI's menu ranking.
fn rank(name: &str, q: &str) -> u8 {
    if q.is_empty() {
        return 1;
    }
    let (n, s) = (name.to_lowercase(), q.to_lowercase());
    if n.starts_with(&s) {
        return 3;
    }
    if n.contains(&s) {
        return 2;
    }
    let mut it = s.chars().peekable();
    for ch in n.chars() {
        if it.peek() == Some(&ch) {
            it.next();
        }
    }
    if it.peek().is_none() { 1 } else { 0 }
}

/// The menu's values: "/name" for commands, paths for mentions.
fn menu_values(ws: &Workspace, text: &str) -> Vec<(String, String)> {
    match menu_of(text) {
        Some(Menu::Slash(q)) => {
            let mut all: Vec<(String, String)> = super::workspace::LOCAL_COMMANDS.iter().map(|(n, d)| (n.to_string(), d.to_string())).collect();
            for c in &ws.commands {
                if !all.iter().any(|(n, _)| n == &c.name) {
                    all.push((c.name.clone(), c.description.clone()));
                }
            }
            let mut r: Vec<(u8, (String, String))> = all.into_iter().map(|c| (rank(&c.0, &q), c)).filter(|(r, _)| *r > 0).collect();
            r.sort_by_key(|x| std::cmp::Reverse(x.0));
            r.into_iter().take(50).map(|(_, (n, d))| (format!("/{n}"), d)).collect()
        }
        Some(Menu::Mention(q, _)) => {
            let Some(files) = &ws.sess.mention_files else { return Vec::new() };
            let ql = q.to_lowercase();
            let mut r: Vec<(u8, &String)> = files.iter().map(|f| (rank(f, &q) + if f.rsplit('/').next().unwrap_or("").to_lowercase().starts_with(&ql) { 2 } else { 0 }, f)).filter(|(r, _)| *r > 0).collect();
            r.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.len().cmp(&b.1.len())));
            r.into_iter().take(40).map(|(_, f)| (f.clone(), String::new())).collect()
        }
        None => Vec::new(),
    }
}

/// Picks the menu's current value into the text (a command runs straight from the menu).
pub fn pick_menu(ws: &mut Workspace, value: Option<String>, run: bool, window: &mut Window, cx: &mut Context<Workspace>) -> bool {
    let text = ws.composer_text(cx);
    let vals = menu_values(ws, &text);
    if vals.is_empty() {
        return false;
    }
    let v = value.unwrap_or_else(|| vals.get(ws.sess.menu_sel.min(vals.len() - 1)).map(|v| v.0.clone()).unwrap_or_default());
    match menu_of(&text) {
        Some(Menu::Slash(_)) => {
            if run {
                ws.set_composer("", window, cx);
                ws.send(if text.trim() == v { text.clone() } else { v }, cx);
            } else {
                ws.set_composer(&format!("{v} "), window, cx);
            }
        }
        Some(Menu::Mention(_, start)) => {
            let next = format!("{}@{} ", &text[..start], v);
            ws.set_composer(&next, window, cx);
        }
        None => return false,
    }
    ws.sess.menu_sel = 0;
    true
}

/// Enter in the composer: a menu pick when one is open, else send.
pub fn on_enter(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    if pick_menu(ws, None, true, window, cx) {
        return;
    }
    ws.submit(window, cx);
}

actions!(niti_composer, [MenuUp, MenuDown, MenuTab, ComposerEscape]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", MenuUp, Some("Composer > Input")),
        KeyBinding::new("down", MenuDown, Some("Composer > Input")),
        KeyBinding::new("tab", MenuTab, Some("Composer > Input")),
        KeyBinding::new("escape", ComposerEscape, Some("Composer > Input")),
    ]);
}

fn composer(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> impl IntoElement {
    let t = tokens(cx).clone();
    let active = ws.s.active;
    let text = ws.composer_text(cx);
    let suggestion = if !active { ws.s.summary.as_ref().and_then(|x| x.next.first().cloned()).unwrap_or_default() } else { String::new() };
    let working = ws.s.working();
    let auto_to = ws.s.steer_target(ws.focused_agent.as_deref());
    let role_of = |id: &str| ws.s.agent(id).map(|a| a.cfg.role.clone()).unwrap_or(id.to_string());
    let target_label = match &ws.target {
        _ if !active => "Team".to_string(),
        Target::Auto | Target::Team => format!("Auto · {}", auto_to.as_deref().map(role_of).unwrap_or_else(|| "lead".into())),
        Target::Broadcast => format!("Everyone working ({})", working.len()),
        Target::Agent(id) => role_of(id),
    };
    let interrupting = active && ws.interrupt && ws.target != Target::Broadcast;
    let short = target_label.trim_start_matches("Auto · ").to_string();
    let placeholder = if active {
        if ws.target == Target::Broadcast { "Message everyone working…".to_string() } else if interrupting { format!("Interrupt {short} — what should it do instead?") } else { format!("Message {short}…") }
    } else if !suggestion.is_empty() {
        format!("{suggestion}   (tab to use)")
    } else if ws.mode == Mode::Plan {
        "What should the team plan?".into()
    } else {
        "What should the team build?".into()
    };
    if ws.sess.placeholder != placeholder {
        ws.sess.placeholder = placeholder.clone();
        let c = ws.composer.clone();
        c.update(cx, |c, cx| c.set_placeholder(placeholder.clone(), window, cx));
    }
    let plan = ws.mode == Mode::Plan;
    let is_planned_run = !plan && !ws.s.planned_goal.is_empty() && text.trim() == ws.s.planned_goal;

    // The menu above: commands or files.
    let mention = matches!(menu_of(&text), Some(Menu::Mention(..)));
    if mention && ws.sess.mention_files.is_none() {
        ws.sess.mention_files = Some(Vec::new());
        ws.call(cx, |api| api.files(), |w, r, cx| {
            w.sess.mention_files = Some(r.unwrap_or_default());
            cx.notify();
        });
    }
    let vals = menu_values(ws, &text);
    let sel = ws.sess.menu_sel.min(vals.len().saturating_sub(1));
    let menu: Option<AnyElement> = (!vals.is_empty()).then(|| {
        let mut list = div().id("composer-menu").max_h(px(288.)).overflow_y_scroll().p(px(4.)).child(div().px(px(8.)).py(px(6.)).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child(if mention { "Files" } else { "Commands" }));
        for (i, (v, d)) in vals.iter().enumerate() {
            let on = i == sel;
            let pick = v.clone();
            let row = div().id(("menu", i)).flex().items_center().gap(px(8.)).h(px(32.)).px(px(8.)).rounded(px(R_SM - 2.)).cursor_pointer().when(on, |d| d.bg(t.accent)).child(icon(if mention { "at-sign" } else { "slash" }, 14., t.muted_fg));
            let row = if mention {
                let (dir, file) = match v.rfind('/') {
                    Some(k) => (v[..=k].to_string(), v[k + 1..].to_string()),
                    None => (String::new(), v.clone()),
                };
                row.child(div().flex().truncate().font_family(MONO).text_size(px(12.5)).child(div().text_color(t.muted_fg).child(dir)).child(file))
            } else {
                row.child(div().font_family(MONO).text_size(px(13.)).child(v.trim_start_matches('/').to_string())).child(div().ml(px(12.)).truncate().text_size(px(12.)).text_color(t.muted_fg).child(d.clone()))
            };
            list = list.child(row.on_mouse_down(MouseButton::Left, cx.listener(move |w, _, window, cx| {
                pick_menu(w, Some(pick.clone()), false, window, cx);
            })));
        }
        div().absolute().left(px(16.)).right(px(16.)).bottom_full().mb(px(4.)).rounded(px(R_LG + 2.)).border_1().border_color(t.border).bg(t.popover).shadow_xl().child(list).into_any_element()
    });

    let me = cx.entity().downgrade();
    let mode_toggle = kit::segmented(
        "composer-mode",
        &[("Build", Some("hammer")), ("Plan", Some("list-checks"))],
        if plan { 1 } else { 0 },
        150.,
        {
            let me = me.clone();
            move |i, _, cx| {
                let _ = me.update(cx, |w, cx| {
                    w.mode = if i == 0 { Mode::Build } else { Mode::Plan };
                    cx.notify();
                });
            }
        },
        cx,
    );

    let target_el: AnyElement = if active {
        let agents: Vec<(String, String, bool)> = ws.s.ordered().map(|a| (a.id.clone(), a.cfg.role.clone(), a.status == AgentStatus::Working)).collect();
        let (cur, interrupt, n_working, auto_name) = (ws.target.clone(), ws.interrupt, working.len(), auto_to.as_deref().map(role_of).unwrap_or_default());
        Button::new("composer-target")
            .ghost()
            .small()
            .icon(ic(if ws.target == Target::Broadcast { "megaphone" } else { "wand" }))
            .label(format!("To: {target_label}"))
            .child(icon("chevron-down", 12., t.muted_fg))
            .dropdown_menu(move |menu, _, _| {
                let set = |target: Target| {
                    let me = me.clone();
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = me.update(cx, |w, cx| {
                            w.target = target.clone();
                            cx.notify();
                        });
                    }
                };
                let me2 = me.clone();
                let mut m = menu
                    .label("Send mid-run messages to")
                    .item(PopupMenuItem::new(format!("Auto · {auto_name}")).icon(ic("wand")).checked(matches!(cur, Target::Auto | Target::Team)).on_click(set(Target::Auto)))
                    .item(PopupMenuItem::new(format!("Everyone working ({n_working})")).icon(ic("megaphone")).checked(cur == Target::Broadcast).disabled(n_working == 0).on_click(set(Target::Broadcast)))
                    .separator()
                    .item(PopupMenuItem::new("Interrupt it now — don't wait").checked(interrupt).disabled(cur == Target::Broadcast).on_click(move |_, _, cx| {
                        let _ = me2.update(cx, |w, cx| {
                            w.interrupt = !w.interrupt;
                            cx.notify();
                        });
                    }))
                    .separator();
                for (id, role, working) in agents.clone() {
                    m = m.item(PopupMenuItem::new(role).icon(ic("user")).checked(cur == Target::Agent(id.clone())).disabled(!working).on_click(set(Target::Agent(id))));
                }
                m
            })
            .into_any_element()
    } else {
        let lead = ws.s.lead_id.as_deref().map(role_of);
        div()
            .id("to-team")
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(28.))
            .min_w_0()
            .px(px(8.))
            .text_size(px(11.5))
            .text_color(t.muted_fg)
            .child(icon("users", 12., t.muted_fg))
            .child("To:")
            .child(div().font_weight(FontWeight::MEDIUM).text_color(t.foreground).child("the team"))
            .when_some(lead, |d, l| d.child(div().truncate().child(format!("· {l} leads"))))
            .tooltip(kit::tip("Every prompt goes to the whole team: the lead plans it into tasks for each agent."))
            .into_any_element()
    };

    let can_send = !text.trim().is_empty();
    let focus_ring = if plan { t.plan.opacity(0.6) } else { t.primary.opacity(0.5) };
    let focused = ws.composer.read(cx).focus_handle(cx).is_focused(window);
    div()
        .relative()
        .flex_none()
        .px(px(16.))
        .pb(px(16.))
        .pt(px(8.))
        .children(menu)
        .child(
            div()
                .key_context("Composer")
                .on_action(cx.listener(|w, _: &MenuUp, window, cx| composer_up(w, window, cx)))
                .on_action(cx.listener(|w, _: &MenuDown, window, cx| composer_down(w, window, cx)))
                .on_action(cx.listener(|w, _: &MenuTab, window, cx| composer_tab(w, window, cx)))
                .on_action(cx.listener(|w, _: &ComposerEscape, window, cx| composer_escape(w, window, cx)))
                .rounded(px(R_LG + 2.))
                .border_1()
                .border_color(if focused { focus_ring } else if active { t.info.opacity(0.3) } else { t.border })
                .bg(t.card)
                .when(focused, |d| d.shadow_md())
                .when(!focused, |d| d.shadow_sm())
                .child(div().px(px(16.)).pt(px(14.)).pb(px(4.)).text_size(px(14.)).child(Textarea::new(&ws.composer).appearance(false)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .h(px(44.))
                        .px(px(10.))
                        .child(mode_toggle)
                        .child(target_el)
                        .child(
                            div()
                                .ml_auto()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(8.))
                                .when(text.starts_with('!'), |d| d.child(div().flex().items_center().gap(px(4.)).text_size(px(11.)).text_color(t.muted_fg).child(icon("terminal", 12., t.muted_fg)).child("shell")))
                                .when(is_planned_run, |d| d.child(div().text_size(px(11.)).text_color(t.plan).child("runs the plan above")))
                                .child(div().flex().items_center().gap(px(4.)).text_size(px(11.)).text_color(t.muted_fg).child(kit::kbd("⏎", &t)).child("send").child(kit::kbd("⇧⏎", &t)).child("newline"))
                                .when(active, |d| d.child(Button::new("stop").outline().small().icon(ic("square")).rounded(ButtonRounded::Large).tooltip("Stop after the current step  esc").on_click(cx.listener(|w, _, _, cx| w.cancel(cx)))))
                                .child({
                                    let b = Button::new("send").small().icon(ic("arrow-up")).rounded(ButtonRounded::Large).disabled(!can_send).tooltip("Send  ⏎");
                                    let b = if plan { b.warning() } else { b.primary() };
                                    b.on_click(cx.listener(|w, _, window, cx| w.submit(window, cx)))
                                }),
                        ),
                ),
        )
}

fn composer_up(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let text = w.composer_text(cx);
    let n = menu_values(w, &text).len();
    if n > 0 {
        w.sess.menu_sel = (w.sess.menu_sel + n - 1) % n;
        return cx.notify();
    }
    if !w.history.is_empty() && (text.is_empty() || w.history_at.is_some()) {
        let i = match w.history_at {
            None => w.history.len() - 1,
            Some(i) => i.saturating_sub(1),
        };
        w.history_at = Some(i);
        let h = w.history[i].clone();
        w.composer.update(cx, |c, cx| c.set_value(h, window, cx));
        return cx.notify();
    }
    window.dispatch_action(Box::new(gpui_component::input::MoveUp), cx);
}

fn composer_down(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let text = w.composer_text(cx);
    let n = menu_values(w, &text).len();
    if n > 0 {
        w.sess.menu_sel = (w.sess.menu_sel + 1) % n;
        return cx.notify();
    }
    if let Some(i) = w.history_at {
        let next = i + 1;
        let v = if next >= w.history.len() {
            w.history_at = None;
            String::new()
        } else {
            w.history_at = Some(next);
            w.history[next].clone()
        };
        w.composer.update(cx, |c, cx| c.set_value(v, window, cx));
        return cx.notify();
    }
    window.dispatch_action(Box::new(gpui_component::input::MoveDown), cx);
}

fn composer_tab(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    if pick_menu(w, None, false, window, cx) {
        return;
    }
    let text = w.composer_text(cx);
    if text.is_empty() && !w.s.active
        && let Some(sug) = w.s.summary.as_ref().and_then(|s| s.next.first().cloned()) {
            w.set_composer(&sug, window, cx);
        }
}

fn composer_escape(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let text = w.composer_text(cx);
    if !menu_values(w, &text).is_empty() {
        let keep = text.trim_end_matches(|c: char| !c.is_whitespace()).trim_end().to_string();
        w.set_composer(&keep, window, cx);
        return;
    }
    if w.s.active {
        // Esc is a reflex for closing things; stopping the whole run takes a second press.
        let now = now_ms();
        if now - w.sess.last_esc < 1500 {
            w.sess.last_esc = 0;
            w.cancel(cx);
        } else {
            w.sess.last_esc = now;
            w.toast(super::app::ToastKind::Info, "Press Esc again to stop the run", None, cx);
        }
        return;
    }
    if !text.is_empty() {
        w.set_composer("", window, cx);
        return;
    }
    if w.focused_agent.is_some() {
        w.focus_agent(None, cx);
    }
}

// --- the files pane ------------------------------------------------------------------------------

impl Workspace {
    /// The project's files, refetched when an agent changes one.
    pub fn load_files(&mut self, cx: &mut Context<Self>) {
        if self.sess.files_epoch == Some(self.s.file_epoch) {
            return;
        }
        self.sess.files_epoch = Some(self.s.file_epoch);
        self.sess.mention_files = None;
        self.call(cx, |api| api.files_full(), |w, r, cx| {
            let (files, truncated) = r.unwrap_or_default();
            w.sess.files = Some(files);
            w.sess.truncated = truncated;
            cx.notify();
        });
    }
}

struct Node {
    name: String,
    path: String,
    dir: bool,
    children: Vec<Node>,
}

fn build_tree(files: &[String]) -> Node {
    let mut root = Node { name: String::new(), path: String::new(), dir: true, children: Vec::new() };
    for f in files {
        let parts: Vec<&str> = f.split('/').collect();
        let mut cur = &mut root;
        for (i, p) in parts.iter().enumerate() {
            let is_dir = i < parts.len() - 1;
            let idx = match cur.children.iter().position(|c| c.name == *p && c.dir == is_dir) {
                Some(k) => k,
                None => {
                    cur.children.push(Node { name: p.to_string(), path: parts[..=i].join("/"), dir: is_dir, children: Vec::new() });
                    cur.children.len() - 1
                }
            };
            cur = &mut cur.children[idx];
        }
    }
    fn sort(n: &mut Node) {
        n.children.sort_by(|a, b| b.dir.cmp(&a.dir).then(a.name.cmp(&b.name)));
        n.children.iter_mut().for_each(sort);
    }
    sort(&mut root);
    root
}

fn context_pane(ws: &mut Workspace, cx: &mut Context<Workspace>) -> impl IntoElement {
    let t = tokens(cx).clone();
    let touched = ws.s.touched.clone();
    let changed = touched.values().filter(|v| !matches!(v, Touch::Read)).count();
    let q = ws.sess.file_filter.read(cx).value().to_lowercase();
    let only = ws.sess.only_touched;
    let body: AnyElement = match ws.sess.files.clone() {
        None => div().py(px(32.)).flex().justify_center().child(kit::spinner("files-load", t.muted_fg, cx)).into_any_element(),
        Some(files) => {
            let visible: Vec<String> = files.into_iter().filter(|f| !only || matches!(touched.get(f), Some(Touch::Modified) | Some(Touch::Added))).filter(|f| q.trim().is_empty() || f.to_lowercase().contains(q.trim())).collect();
            if visible.is_empty() {
                div().h(px(160.)).child(kit::empty_state(if only { "file-diff" } else { "search-x" }, if only { "No files changed yet" } else { "No files match" }, None, true, &t)).into_any_element()
            } else {
                let tree = build_tree(&visible);
                let auto_open = !q.trim().is_empty() || only;
                let mut rows: Vec<AnyElement> = Vec::new();
                render_nodes(ws, &tree, 0, auto_open, &touched, &mut rows, cx);
                div().flex().flex_col().children(rows).into_any_element()
            }
        }
    };
    let truncated = ws.sess.truncated.then(|| ws.sess.files.as_ref().map(|f| f.len()).unwrap_or(0));
    div()
        .size_full()
        .flex()
        .flex_col()
        .min_h_0()
        .bg(t.sidebar.opacity(0.4))
        .child(div().flex().flex_none().items_center().gap(px(8.)).h(px(44.)).px(px(12.)).border_b_1().border_color(t.border).child(icon("folder-tree", 16., t.muted_fg)).child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child("Files")).child(div().ml_auto().child(Button::new("hide-files").ghost().small().icon(ic("x")).on_click(cx.listener(|w, _, _, cx| w.toggle_context_pane(Some(false), cx))))))
        .child(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(8.))
                .p(px(10.))
                .border_b_1()
                .border_color(t.border)
                .child(Input::new(&ws.sess.file_filter).small().prefix(icon("search", 14., t.muted_fg)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(2.))
                        .child(div().flex().gap(px(4.)).text_size(px(11.)).text_color(t.muted_fg).child("Changed only").when(changed > 0, |d| d.child(div().text_color(t.warning).child(format!("({changed})")))))
                        .child(Switch::new("only-touched").small().checked(only).on_click(cx.listener(|w, v: &bool, _, cx| {
                            w.sess.only_touched = *v;
                            cx.notify();
                        }))),
                ),
        )
        .child(div().id("tree").flex_1().min_h_0().overflow_y_scroll().p(px(6.)).child(body).when_some(truncated, |d, n| d.child(div().px(px(8.)).py(px(8.)).text_size(px(11.)).text_color(t.muted_fg).child(format!("Showing the first {n} files.")))))
}

fn render_nodes(ws: &Workspace, n: &Node, depth: usize, auto_open: bool, touched: &HashMap<String, Touch>, out: &mut Vec<AnyElement>, cx: &mut Context<Workspace>) {
    let t = tokens(cx).clone();
    for c in &n.children {
        if c.dir {
            let open = auto_open || ws.sess.expanded.contains(&c.path);
            let pre = format!("{}/", c.path);
            let edited = touched.iter().any(|(p, k)| p.starts_with(&pre) && !matches!(k, Touch::Read));
            let path = c.path.clone();
            out.push(
                div()
                    .id(SharedString::from(format!("dir-{}", c.path)))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .h(px(24.))
                    .pl(px(4. + depth as f32 * 12.))
                    .pr(px(4.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.accent))
                    .child(icon(if open { "chevron-down" } else { "chevron-right" }, 12., t.muted_fg))
                    .child(icon(if open { "folder-open" } else { "folder" }, 14., t.primary.opacity(0.8)))
                    .child(div().truncate().text_size(px(12.)).child(c.name.clone()))
                    .when(edited, |d| d.child(div().ml_auto().size(px(6.)).rounded_full().bg(t.warning)))
                    .on_click(cx.listener(move |w, _, _, cx| {
                        if !w.sess.expanded.remove(&path) {
                            w.sess.expanded.insert(path.clone());
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            if open {
                render_nodes(ws, c, depth + 1, auto_open, touched, out, cx);
            }
        } else {
            let mark = touched.get(&c.path).copied();
            let on = ws.active_file.as_deref() == Some(&c.path);
            let (label, mc) = match mark {
                Some(Touch::Modified) => ("M", t.warning),
                Some(Touch::Added) => ("A", t.success),
                Some(Touch::Read) => ("·", t.muted_fg),
                None => ("", t.muted_fg),
            };
            let path = c.path.clone();
            out.push(
                div()
                    .id(SharedString::from(format!("file-{}", c.path)))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(24.))
                    .pl(px(20. + depth as f32 * 12.))
                    .pr(px(4.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(tint(t.primary, 10.)).text_color(t.primary))
                    .when(!on, |d| d.hover(|s| s.bg(t.accent)))
                    .child(icon("file", 14., t.muted_fg))
                    .child(div().truncate().text_size(px(12.)).when(mark == Some(Touch::Modified), |d| d.text_color(t.warning)).when(mark == Some(Touch::Added), |d| d.text_color(t.success)).child(c.name.clone()))
                    .when(mark.is_some(), |d| d.child(div().ml_auto().font_family(MONO).text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(mc).child(label)))
                    .on_click(cx.listener(move |w, _, _, cx| w.view_file(&path, cx)))
                    .into_any_element(),
            );
        }
    }
}
