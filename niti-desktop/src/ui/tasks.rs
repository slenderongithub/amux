//! The task board (niti-app/.../features/tasks): the goal and its progress, a board by status or
//! the dependency graph, and a sheet with one task's details (reassign while it waits).

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::text::TextView;
use gpui_component::Sizable as _;
use std::collections::HashMap;

use super::app::ToastKind;
use super::kit::{self, ic, icon};
use super::session::task_glyph;
use super::theme::{MONO, R_LG, R_XL, tint, tokens};
use super::workspace::{Mode, Page, Workspace};
use crate::core::types::{Task, TaskStatus};
use crate::state::reducer::AgentView;

#[derive(Default)]
pub struct TasksUi {
    pub graph: bool,
    pub open: Option<String>,
    pub full: Option<Task>,
}

pub const COL_W: f32 = 250.;
const COL_GAP: f32 = 70.;
const ROW_H: f32 = 132.;
const ROW_GAP: f32 = 16.;
const PAD: f32 = 24.;

/// Columns by dependency depth (longest path from a task with no prerequisites). Cycles or
/// unknown ids, a malformed plan, fall back to depth 0 rather than looping.
pub fn layout_dag(tasks: &[Task]) -> (HashMap<String, (f32, f32)>, f32, f32) {
    let by_id: HashMap<&str, &Task> = tasks.iter().map(|t| (t.id.as_str(), t)).collect();
    let mut depth: HashMap<String, usize> = HashMap::new();
    fn d(id: &str, by: &HashMap<&str, &Task>, depth: &mut HashMap<String, usize>, visiting: &mut Vec<String>) -> usize {
        if let Some(v) = depth.get(id) {
            return *v;
        }
        if visiting.iter().any(|x| x == id) {
            return 0;
        }
        visiting.push(id.to_string());
        let deps: Vec<String> = by.get(id).and_then(|t| t.depends_on.clone()).unwrap_or_default().into_iter().filter(|x| by.contains_key(x.as_str())).collect();
        let v = deps.iter().map(|x| d(x, by, depth, visiting)).max().map(|m| m + 1).unwrap_or(0);
        visiting.retain(|x| x != id);
        depth.insert(id.to_string(), v);
        v
    }
    let mut visiting = Vec::new();
    for t in tasks {
        d(&t.id, &by_id, &mut depth, &mut visiting);
    }
    let mut cols: Vec<Vec<String>> = Vec::new();
    for t in tasks {
        let c = depth[&t.id];
        while cols.len() <= c {
            cols.push(Vec::new());
        }
        cols[c].push(t.id.clone());
    }
    let mut pos = HashMap::new();
    let mut max_rows = 0;
    for (c, ids) in cols.iter().enumerate() {
        max_rows = max_rows.max(ids.len());
        for (r, id) in ids.iter().enumerate() {
            pos.insert(id.clone(), (PAD + c as f32 * (COL_W + COL_GAP), PAD + r as f32 * (ROW_H + ROW_GAP)));
        }
    }
    let n = cols.len() as f32;
    let m = max_rows as f32;
    (pos, PAD * 2. + n * COL_W + (n - 1.).max(0.) * COL_GAP, PAD * 2. + m * ROW_H + (m - 1.).max(0.) * ROW_GAP)
}


fn task_card(task: &Task, agents: &HashMap<String, AgentView>, compact: bool, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let t = tokens(cx).clone();
    let who = agents.get(task.assigned_to.as_deref().or(task.role.as_deref()).unwrap_or(""));
    let running = task.status == TaskStatus::InProgress;
    let (glyph, gc) = task_glyph(task.status, &t);
    let id = task.id.clone();
    let deps = task.depends_on.clone().unwrap_or_default();
    kit::card(&t)
        .id(SharedString::from(format!("task-{}", task.id)))
        .relative()
        .flex()
        .flex_col()
        .gap(px(8.))
        .overflow_hidden()
        .rounded(px(R_LG - 2.))
        .px(px(12.))
        .py(px(10.))
        .cursor_pointer()
        .hover(|s| s.shadow_md())
        .when(task.status == TaskStatus::Done, |d| d.opacity(0.8))
        // The running bar sits on the card's straight top edge, between its rounded corners.
        .when(running, |d| d.child(div().absolute().top_0().left(px(R_LG)).right(px(R_LG)).h(px(3.)).rounded_b(px(2.)).bg(t.info).with_animation(SharedString::from(format!("pulse-{}", task.id)), Animation::new(std::time::Duration::from_millis(1400)).repeat().with_easing(ease_in_out), |d, p| d.opacity(0.4 + 0.6 * (1.0 - (p * 2.0 - 1.0).abs())))))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().font_family(MONO).text_size(px(10.5)).text_color(t.muted_fg).child(task.id.clone()))
                .when(task.attempts.unwrap_or(0) > 0, |d| d.child(kit::badge("", kit::BadgeKind::Outline, &t).h(px(16.)).px(px(4.)).text_size(px(9.5)).child(icon("rotate-ccw", 10., t.muted_fg)).child(task.attempts.unwrap_or(0).to_string())))
                .child(div().ml_auto().font_family(MONO).text_size(px(11.)).text_color(gc).child(glyph)),
        )
        .child(div().text_size(px(12.5)).line_height(relative(1.4)).line_clamp(if compact { 2 } else { 4 }).when(task.status == TaskStatus::Done, |d| d.text_color(t.muted_fg)).child(task.description.clone()))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(match who {
                    Some(a) => {
                        let c = t.agent(a.index);
                        div().flex().min_w_0().items_center().gap(px(6.)).rounded_full().py(px(2.)).pl(px(2.)).pr(px(8.)).bg(tint(c, 12.)).text_size(px(11.)).child(super::kit::avatar(a.index, 14., false, false, None, cx)).child(div().truncate().text_color(c).child(a.cfg.role.clone())).into_any_element()
                    }
                    None => div().text_size(px(11.)).text_color(t.muted_fg).child("unassigned").into_any_element(),
                })
                .when(!deps.is_empty(), |d| d.child(div().ml_auto().truncate().font_family(MONO).text_size(px(10.5)).text_color(t.muted_fg).child(format!("↳ after {}", deps.join(", "))))),
        )
        .on_click(cx.listener(move |w, _, _, cx| open_task(w, &id, cx)))
}

fn open_task(w: &mut Workspace, id: &str, cx: &mut Context<Workspace>) {
    w.tasks_ui.open = Some(id.to_string());
    w.tasks_ui.full = None;
    let want = id.to_string();
    // The board's tasks come from plan events; acceptance and output live on the core's copy.
    w.call(cx, |api| api.session(), move |w, r, cx| {
        if let Ok(s) = r
            && w.tasks_ui.open.as_deref() == Some(&want) {
                w.tasks_ui.full = s.tasks.into_iter().find(|t| t.id == want);
                cx.notify();
            }
    });
    cx.notify();
}

pub fn render(w: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let t = tokens(cx).clone();
    if w.s.tasks.is_empty() {
        return div()
            .size_full()
            .p(px(24.))
            .child(
                kit::empty_state("list-checks", "No tasks yet", Some("Plan a goal and the lead splits it into tasks here.".into()), false, &t).child(Button::new("plan-something").primary().icon(ic("list-checks")).label("Plan something").on_click(cx.listener(|w, _, window, cx| {
                    w.mode = Mode::Plan;
                    w.go(Page::Session, cx);
                    w.composer.update(cx, |c, cx| c.focus(window, cx));
                }))),
            )
            .into_any_element();
    }
    let c = w.s.task_counts();
    let agents = w.s.agents.clone();
    let graph = w.tasks_ui.graph;
    let me = cx.entity().downgrade();
    let toggle = kit::segmented(
        "tasks-view",
        &[("List", None), ("Dependencies", None)],
        if graph { 1 } else { 0 },
        0.,
        move |i, _, cx| {
            let _ = me.update(cx, |w, cx| {
                w.tasks_ui.graph = i == 1;
                cx.notify();
            });
        },
        cx,
    );
    let header = div()
        .relative()
        .flex_none()
        .border_b_1()
        .border_color(t.border)
        .px(px(24.))
        .pb(px(16.))
        .pt(px(20.))
        .child({
            let status: AnyElement = if w.s.active { kit::dot_chip("Running", t.info, &t).into_any_element() } else if c.failed > 0 { kit::dot_chip(format!("{} failed", c.failed), t.destructive, &t).into_any_element() } else if c.done == c.total { kit::status_pill("Completed", "check", super::theme::Tone::Success, &t).into_any_element() } else { kit::dot_chip("Paused", t.warning, &t).into_any_element() };
            let mut meta: Vec<(String, SharedString)> = vec![("list-checks".into(), format!("{}/{} done", c.done, c.total).into())];
            if c.running > 0 {
                meta.push(("play".into(), format!("{} running", c.running).into()));
            }
            if c.pending > 0 {
                meta.push(("clock".into(), format!("{} waiting", c.pending).into()));
            }
            meta.push(("users".into(), format!("{} agents", agents.len()).into()));
            {
                let _ = meta;
                kit::page_header_with(if w.s.goal.is_empty() { "Tasks".to_string() } else { w.s.goal.clone() }, Some(status), vec![], Some(toggle.into_any_element()), &t)
            }
        })
;

    let body: AnyElement = if !graph {
        // A table (the owner: minimal): one row per task in plan order — id, what, who, after
        // what, and its state as a label.
        let head = div().flex().items_center().gap(px(16.)).h(px(34.)).px(px(24.)).border_b_1().border_color(t.border).text_size(px(11.5)).text_color(t.muted_fg).child(div().w(px(36.)).child("#")).child(div().flex_1().child("Task")).child(div().w(px(140.)).child("Agent")).child(div().w(px(96.)).child("After")).child(div().w(px(92.)).child("Status"));
        let mut rows = div().id("task-rows").flex_1().min_h_0().overflow_y_scroll().flex().flex_col();
        let hover = t.muted.opacity(0.5);
        for (i, task) in w.s.tasks.iter().enumerate() {
            let who = task.assigned_to.as_deref().or(task.role.as_deref()).and_then(|r| agents.get(r).or_else(|| agents.values().find(|a| a.cfg.role == r)));
            let (word, c) = match task.status {
                TaskStatus::Done => ("Done", t.success),
                TaskStatus::InProgress => ("Running", t.info),
                TaskStatus::Pending => ("Waiting", t.muted_fg),
                TaskStatus::Failed => ("Failed", t.destructive),
            };
            let id = task.id.clone();
            rows = rows.child(kit::rise(
                SharedString::from(format!("trow-in-{}", task.id)),
                i,
                div()
                    .id(SharedString::from(format!("trow-{}", task.id)))
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .min_h(px(48.))
                    .px(px(24.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(t.border)
                    .cursor_pointer()
                    .hover(move |st| st.bg(hover))
                    .child(div().w(px(36.)).font_family(MONO).text_size(px(12.)).text_color(t.muted_fg).child(task.id.clone()))
                    .child(div().flex_1().min_w_0().text_size(px(13.)).when(task.status == TaskStatus::Done, |d| d.text_color(t.muted_fg)).child(task.description.clone()))
                    .child(div().w(px(140.)).flex().items_center().gap(px(8.)).min_w_0().text_size(px(12.5)).child(match who {
                        Some(a) => div().flex().items_center().gap(px(8.)).min_w_0().child(kit::avatar(a.index, 18., a.status == crate::state::reducer::AgentStatus::Working, false, None, cx)).child(div().truncate().child(a.cfg.role.clone())).into_any_element(),
                        None => div().text_color(t.muted_fg).child("Unassigned").into_any_element(),
                    }))
                    .child(div().w(px(96.)).truncate().font_family(MONO).text_size(px(12.)).text_color(t.muted_fg).child(match task.depends_on.as_ref().filter(|d| !d.is_empty()) { Some(d) => d.join(", "), None => "—".to_string() }))
                    .child(div().w(px(92.)).flex().child(kit::dot_chip(word, c, &t)))
                    .on_click(cx.listener(move |w, _, _, cx| open_task(w, &id, cx))),
                cx,
            ));
        }
        div().size_full().flex().flex_col().child(head).child(rows).into_any_element()
    } else {
        task_graph(w, &agents, cx)
    };
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .min_h_0()
        .child(header)
        .child(div().flex_1().min_h_0().child(body))
        .children(task_sheet(w, window, cx))
        .into_any_element()
}

fn task_graph(w: &mut Workspace, agents: &HashMap<String, AgentView>, cx: &mut Context<Workspace>) -> AnyElement {
    let t = tokens(cx).clone();
    let tasks = w.s.tasks.clone();
    let (pos, width, height) = layout_dag(&tasks);
    let status: HashMap<String, TaskStatus> = tasks.iter().map(|x| (x.id.clone(), x.status)).collect();
    let edges: Vec<(String, String)> = tasks.iter().flat_map(|x| x.depends_on.clone().unwrap_or_default().into_iter().filter(|d| pos.contains_key(d)).map(move |d| (d, x.id.clone()))).collect();
    let (pos2, st2, tk) = (pos.clone(), status.clone(), t.clone());
    let lines = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            for (from, to) in &edges {
                let (a, b) = (pos2[from], pos2[to]);
                let o = bounds.origin;
                let (x1, y1) = (a.0 + COL_W, a.1 + 40.);
                let (x2, y2) = (b.0, b.1 + 40.);
                let mx = (x1 + x2) / 2.;
                let done = st2.get(from) == Some(&TaskStatus::Done);
                let color = if done { tk.success.opacity(0.6) } else { tk.border };
                let mut p = PathBuilder::stroke(px(1.5));
                p.move_to(point(o.x + px(x1), o.y + px(y1)));
                p.cubic_bezier_to(point(o.x + px(x2), o.y + px(y2)), point(o.x + px(mx), o.y + px(y1)), point(o.x + px(mx), o.y + px(y2)));
                if let Ok(path) = p.build() {
                    window.paint_path(path, color);
                }
                let dot = Bounds::centered_at(point(o.x + px(x2), o.y + px(y2)), size(px(6.), px(6.)));
                window.paint_quad(fill(dot, if done { tk.success } else { tk.muted_fg }).corner_radii(px(3.)));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .w(px(width))
    .h(px(height));
    let mut area = div().relative().w(px(width)).h(px(height)).child(lines);
    for task in &tasks {
        let (x, y) = pos[&task.id];
        area = area.child(div().absolute().left(px(x)).top(px(y)).w(px(COL_W)).child(task_card(task, agents, true, cx)));
    }
    div().id("task-graph").size_full().overflow_scroll().child(area).into_any_element()
}

fn task_sheet(w: &mut Workspace, _window: &mut Window, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let t = tokens(cx).clone();
    let id = w.tasks_ui.open.clone()?;
    let base = w.s.tasks.iter().find(|x| x.id == id)?.clone();
    let full = w.tasks_ui.full.clone().unwrap_or_default();
    let task = Task {
        output: full.output.clone().or(base.output.clone()),
        acceptance: full.acceptance.clone().or(base.acceptance.clone()),
        handoff_to: full.handoff_to.clone().or(base.handoff_to.clone()),
        ..base.clone()
    };
    let who = w.s.agent(task.assigned_to.as_deref().or(task.role.as_deref()).unwrap_or("")).cloned();
    let dependents: Vec<String> = w.s.tasks.iter().filter(|x| x.depends_on.as_ref().is_some_and(|d| d.contains(&task.id))).map(|x| x.id.clone()).collect();
    let field = |label: &str, body: AnyElement| div().flex().flex_col().gap(px(6.)).child(kit::eyebrow(label.to_string(), &t)).child(body);
    let (glyph, gc) = task_glyph(task.status, &t);
    let order: Vec<(String, String, usize)> = w.s.ordered().map(|a| (a.id.clone(), a.cfg.role.clone(), a.index)).collect();

    let assigned: AnyElement = if task.status == TaskStatus::Pending {
        let me = cx.entity().downgrade();
        let tid = task.id.clone();
        let cur = who.as_ref().map(|a| a.cfg.role.clone()).unwrap_or_else(|| "Pick an agent".into());
        Button::new("reassign")
            .outline()
            .small()
            .label(cur)
            .child(icon("chevron-down", 12., t.muted_fg))
            .dropdown_menu(move |menu, _, _| {
                let mut m = menu;
                for (aid, role, _) in order.clone() {
                    let (me, tid) = (me.clone(), tid.clone());
                    m = m.item(PopupMenuItem::new(role.clone()).icon(ic("user")).on_click(move |_, _, cx| {
                        let (aid2, tid2, role2, tid3) = (aid.clone(), tid.clone(), role.clone(), tid.clone());
                        let _ = me.update(cx, |w, cx| {
                            w.call(cx, move |api| api.reassign(&tid2, &aid2), move |w, r, cx| match r {
                                Ok(_) => w.toast(ToastKind::Success, format!("{tid3} → {role2}"), None, cx),
                                Err(e) => w.toast(ToastKind::Error, e.to_string(), None, cx),
                            });
                        });
                    }));
                }
                m
            })
            .into_any_element()
    } else if let Some(a) = &who {
        div().flex().items_center().gap(px(8.)).text_size(px(14.)).child(kit::avatar(a.index, 20., false, false, None, cx)).child(a.cfg.role.clone()).child(div().font_family(MONO).text_size(px(12.)).text_color(t.muted_fg).child(a.cfg.model.clone())).into_any_element()
    } else {
        kit::muted("—", 14., &t).into_any_element()
    };

    let mut fields = div().flex().flex_col().gap(px(20.)).p(px(16.)).child(field("Assigned to", assigned));
    if let Some(deps) = task.depends_on.clone().filter(|d| !d.is_empty()) {
        let mut row = div().flex().flex_wrap().gap(px(6.));
        for d in deps {
            let st = w.s.tasks.iter().find(|x| x.id == d).map(|x| x.status).unwrap_or(TaskStatus::Pending);
            let dd = d.clone();
            row = row.child(Button::new(SharedString::from(format!("dep-{d}"))).outline().xsmall().label(format!("{} {d}", task_glyph(st, &t).0)).on_click(cx.listener(move |w, _, _, cx| open_task(w, &dd, cx))));
        }
        fields = fields.child(field("Waits for", row.into_any_element()));
    }
    if !dependents.is_empty() {
        let mut row = div().flex().flex_wrap().gap(px(6.));
        for d in dependents {
            let dd = d.clone();
            row = row.child(Button::new(SharedString::from(format!("unb-{d}"))).outline().xsmall().label(d.clone()).icon(ic("arrow-right")).on_click(cx.listener(move |w, _, _, cx| open_task(w, &dd, cx))));
        }
        fields = fields.child(field("Unblocks", row.into_any_element()));
    }
    if let Some(h) = task.handoff_to.clone().filter(|h| !h.is_empty()) {
        let mut row = div().flex().flex_wrap().gap(px(6.));
        for x in h {
            let name = w.s.agent(&x).map(|a| a.cfg.role.clone()).unwrap_or(x);
            row = row.child(kit::badge("", kit::BadgeKind::Secondary, &t).child(icon("send", 12., t.muted_fg)).child(name));
        }
        fields = fields.child(field("Hands off to", row.into_any_element()));
    }
    if let Some(a) = task.acceptance.clone().filter(|a| !a.is_empty()) {
        fields = fields.child(field("Done when", div().text_size(px(14.)).line_height(relative(1.6)).child(a).into_any_element()));
    }
    if task.attempts.unwrap_or(0) > 0 {
        fields = fields.child(field("Attempts", div().text_size(px(14.)).child(task.attempts.unwrap_or(0).to_string()).into_any_element()));
    }
    let result: AnyElement = match task.output.clone().filter(|o| !o.is_empty()) {
        Some(o) => div().rounded(px(R_LG - 2.)).border_1().border_color(t.border).bg(t.muted.opacity(0.3)).p(px(12.)).child(TextView::markdown("task-out", o).text_size(px(13.))).into_any_element(),
        None => kit::muted(match task.status {
            TaskStatus::InProgress => "Still working…",
            TaskStatus::Pending => "Not started.",
            _ => "No result text.",
        }, 14., &t).into_any_element(),
    };
    fields = fields.child(field("Result", result));

    Some(
        div()
            .absolute()
            .inset_0()
            .child(div().id("task-scrim").absolute().inset_0().occlude().bg(t.scrim).on_click(cx.listener(|w, _, _, cx| {
                w.tasks_ui.open = None;
                cx.notify();
            })))
            .child(
                div()
                    .id("task-sheet")
                    .absolute()
                    .top(px(8.))
                    .bottom(px(8.))
                    .right(px(8.))
                    .w(px(560.))
                    .max_w(relative(0.92))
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
                            .flex_col()
                            .gap(px(6.))
                            .border_b_1()
                            .border_color(t.border)
                            .p(px(16.))
                            .child(div().flex().items_center().gap(px(8.)).text_size(px(12.)).text_color(t.muted_fg).child(div().font_family(MONO).child(task.id.clone())).child(div().text_color(gc).child(format!("{glyph} {}", match task.status {
                                TaskStatus::Pending => "pending",
                                TaskStatus::InProgress => "in progress",
                                TaskStatus::Done => "done",
                                TaskStatus::Failed => "failed",
                            }))).child(div().ml_auto().child(Button::new("task-close").ghost().xsmall().icon(ic("x")).on_click(cx.listener(|w, _, _, cx| {
                                w.tasks_ui.open = None;
                                cx.notify();
                            })))))
                            .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.35)).child(task.description.clone())),
                    )
                    .child(div().id("task-fields").flex_1().min_h_0().overflow_y_scroll().child(fields))
                    .with_animation(SharedString::from(format!("sheet-{id}")), Animation::new(std::time::Duration::from_millis(200)).with_easing(ease_out_quint()), |d, p| d.right(px(-(1.0 - p) * 60.)).opacity(p)),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::{COL_GAP, COL_W, PAD, layout_dag};
    use crate::core::types::Task;

    #[test]
    fn dag_columns_by_depth() {
        let mk = |id: &str, deps: &[&str]| Task { id: id.into(), depends_on: Some(deps.iter().map(|s| s.to_string()).collect()), ..Task::default() };
        let tasks = vec![mk("a", &[]), mk("b", &["a"]), mk("c", &["a"]), mk("d", &["b", "c"]), mk("x", &["x"])];
        let (pos, w, _) = layout_dag(&tasks);
        assert_eq!(pos["a"].0, PAD);
        assert_eq!(pos["b"].0, PAD + COL_W + COL_GAP);
        assert_eq!(pos["d"].0, PAD + 2. * (COL_W + COL_GAP));
        assert_eq!(pos["x"].0, PAD + COL_W + COL_GAP); // the cycle guard returns 0, so x sits one column in, as in the Electron app
        assert!(w > 3. * COL_W);
    }
}
