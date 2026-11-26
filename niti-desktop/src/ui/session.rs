//! The session page: the team down the left, one transcript (or every agent's, side by side) in
//! the middle, and a floating composer with the pending approvals stacked above it.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::input::Textarea;
use gpui_component::text::TextView;

use super::kit::{self, Variant, icon, motion, spring};
use super::theme::{MONO, R_CARD, R_PANEL, Tokens, Tone, tokens};
use super::workspace::{Mode, Target, Workspace};
use crate::core::types::*;
use crate::state::diff::{RowKind, to_rows, parse_unified};
use crate::state::format::{fmt_cost, fmt_tokens};
use crate::state::humanize::{NoteTone, fmt_dur, group_label, tool_dur};
use crate::state::reducer::{AgentStatus, AgentView, Item, ItemKind, RenderItem, ToolStatus, group_items};

const DIFF_ROWS: usize = 48;
const SHELL_LINES: usize = 14;

pub fn status_chip(a: &AgentView, t: &Tokens) -> Div {
    match a.status {
        AgentStatus::Working => kit::chip("Working", Tone::Info, Some("loader-circle"), t),
        AgentStatus::Done => kit::chip("Done", Tone::Success, Some("circle-check"), t),
        AgentStatus::Failed => kit::chip("Failed", Tone::Danger, Some("circle-x"), t),
        AgentStatus::Idle => kit::chip("Idle", Tone::Neutral, None, t),
    }
}

impl Workspace {
    pub fn render_session(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let empty = self.s.ordered().all(|a| a.items.is_empty()) && !self.s.active && self.s.summary.is_none();
        let main: AnyElement = if empty {
            self.render_welcome(cx).into_any_element()
        } else if let Some(id) = self.focus.clone().filter(|id| self.s.agents.contains_key(id)) {
            div().size_full().px(px(4.)).pb(px(150.)).child(self.render_transcript(&id, true, cx)).into_any_element()
        } else {
            let ids: Vec<String> = self.s.order.clone();
            let n = ids.len().max(1);
            let mut row = div().id("columns").flex().gap(px(14.)).size_full().pb(px(150.)).overflow_x_scroll();
            for id in ids {
                row = row.child(div().h_full().flex_1().min_w(px(if n > 2 { 380. } else { 420. })).child(self.render_transcript(&id, n == 1, cx)));
            }
            row.into_any_element()
        };
        div()
            .relative()
            .size_full()
            .flex()
            .gap(px(14.))
            .pl(px(4.))
            .pr(px(20.))
            .pt(px(6.))
            .child(self.render_team(cx))
            .child(div().relative().flex_1().min_w_0().h_full().child(main).child(
                div()
                    .absolute()
                    .bottom(px(10.))
                    .left_0()
                    .right_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.))
                    .child(self.render_approvals(cx))
                    .child(self.render_composer(cx)),
            ))
            .when(t.dark, |d| d)
    }

    /// The team as a column of cards: avatar, role, model, state, what it's doing now.
    fn render_team(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let all = self.focus.is_none();
        let mut col = div().id("team").flex().flex_col().gap(px(6.)).w(px(232.)).flex_none().h_full().overflow_y_scroll().pb(px(16.));
        col = col.child(
            div()
                .id("team-all")
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(12.))
                .py(px(9.))
                .rounded(px(14.))
                .cursor_pointer()
                .when(all, |d| d.bg(t.card).shadow(t.lift()))
                .when(!all, |d| d.hover(|s| s.bg(t.hover)))
                .child(div().size(px(28.)).rounded(px(9.)).bg(t.sunken).flex().items_center().justify_center().child(icon("layers", 14., t.ink_2)))
                .child(div().flex_1().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("Everyone"))
                .child(kit::caption(format!("{}", self.s.order.len()), &t))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.focus = None;
                    cx.notify();
                })),
        );
        col = col.child(div().px(px(12.)).pt(px(10.)).pb(px(2.)).child(kit::eyebrow("Team", &t)));
        for a in self.s.ordered() {
            let on = self.focus.as_deref() == Some(&a.id);
            let id = a.id.clone();
            let lead = self.s.lead_id.as_deref() == Some(&a.id);
            let color = t.agent(a.index);
            let working = a.status == AgentStatus::Working;
            let ctx = a.ctx_pct();
            col = col.child(
                div()
                    .id(SharedString::from(format!("agent-{}", a.id)))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(12.))
                    .rounded(px(16.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(t.card).shadow(t.lift()))
                    .when(!on, |d| d.hover(|s| s.bg(t.hover)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(kit::avatar(a.index, 34., working.then_some(color), &t))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .flex_1()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(5.))
                                            .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).truncate().child(a.cfg.role.clone()))
                                            .when(lead, |d| d.child(icon("crown", 12., t.tones.warning.1))),
                                    )
                                    .child(div().text_size(px(11.5)).text_color(t.ink_3).truncate().child(a.cfg.model.clone())),
                            )
                            .child(if working { kit::live_dot(SharedString::from(format!("live-{}", a.id)), color, cx) } else { div().into_any_element() }),
                    )
                    .when(!a.activity.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(t.ink_2).line_clamp(2).child(a.activity.clone())))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(status_chip(a, &t))
                            .child(div().flex_1().child(kit::progress(SharedString::from(format!("ctx-{}", a.id)), ctx as f32, 4., cx)))
                            .child(kit::caption(fmt_tokens(a.usage.input_tokens + a.usage.output_tokens), &t)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.focus = Some(id.clone());
                        cx.notify();
                    })),
            );
        }
        // The orchestrator's own problems (run failures, sandbox warnings).
        for (i, it) in self.s.system.iter().rev().take(3).enumerate() {
            if let ItemKind::Note { text, tone, .. } = &it.kind {
                col = col.child(
                    div()
                        .id(SharedString::from(format!("sys-{i}")))
                        .mt(px(6.))
                        .p(px(10.))
                        .rounded(px(12.))
                        .bg(t.tone(if *tone == NoteTone::Error { Tone::Danger } else { Tone::Warning }).0)
                        .text_size(px(11.5))
                        .text_color(t.tone(if *tone == NoteTone::Error { Tone::Danger } else { Tone::Warning }).1)
                        .child(text.clone()),
                );
            }
        }
        col
    }

    fn render_welcome(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let ideas = ["Add tests for the parts with none", "Find and fix one real bug", "Explain how this project fits together", "Tidy the README"];
        let mut chips = div().flex().flex_wrap().justify_center().gap(px(8.)).max_w(px(620.));
        for (i, idea) in ideas.iter().enumerate() {
            let text = idea.to_string();
            chips = chips.child(
                div()
                    .id(SharedString::from(format!("idea-{i}")))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(12.))
                    .h(px(32.))
                    .rounded_full()
                    .bg(t.card)
                    .shadow(t.lift())
                    .text_size(px(12.5))
                    .text_color(t.ink_2)
                    .cursor_pointer()
                    .hover(|s| s.text_color(t.ink))
                    .child(icon("sparkles", 13., t.accent))
                    .child(*idea)
                    .on_click(cx.listener(move |this, _, window, cx| this.set_composer(&text, window, cx)))
                    .with_spring(SharedString::from(format!("idea-in-{i}")), spring(motion::BOUNCY, 1.0f32, cx).from(-(i as f32) * 0.25), |d, v| {
                        let v = v.clamp(0.0, 1.0);
                        d.opacity(v).mt(px((1.0 - v) * 10.0))
                    }),
            );
        }
        let n = self.s.order.len();
        let mut faces = div().flex().items_center();
        for a in self.s.ordered() {
            faces = faces.child(div().ml(px(-8.)).child(kit::avatar(a.index, 40., Some(t.ground), &t)));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(18.))
            .pb(px(170.))
            .child(faces.pl(px(8.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .child(div().text_size(px(30.)).font_weight(FontWeight::BOLD).child("What should the team build?"))
                    .child(div().text_size(px(14.)).text_color(t.ink_3).child(format!(
                        "{n} agent{} ready. The lead plans your goal into tasks across the team.",
                        if n == 1 { "" } else { "s" }
                    ))),
            )
            .child(chips)
    }

    fn render_transcript(&self, id: &str, wide: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let Some(a) = self.s.agent(id) else { return div() };
        let color = t.agent(a.index);
        let lead = self.s.lead_id.as_deref() == Some(id);
        let mut body = div().flex().flex_col().gap(px(10.)).px(px(if wide { 28. } else { 18. })).pt(px(6.)).pb(px(20.));
        if wide {
            body = body.max_w(px(860.)).mx_auto().w_full();
        }
        if a.items.is_empty() {
            body = body.child(div().py(px(30.)).flex().justify_center().child(kit::caption(if a.status == AgentStatus::Working { "Thinking…" } else { "Nothing yet" }, &t)));
        }
        for ri in group_items(&a.items) {
            body = body.child(self.render_item(&a.id, ri, cx));
        }
        if lead
            && let Some(sum) = &self.s.summary {
                body = body.child(self.render_summary(sum, cx));
            }
        if a.status == AgentStatus::Working && !a.items.last().is_some_and(|i| matches!(i.kind, ItemKind::Tool { status: ToolStatus::Running, .. } | ItemKind::Text { streaming: true, .. })) {
            body = body.child(div().flex().items_center().gap(px(8.)).child(kit::spinner(SharedString::from(format!("think-{id}")), 14., t.ink_3, cx)).child(kit::caption("Thinking", &t)));
        }
        let scroll_id = SharedString::from(format!("tx-{id}"));
        kit::card(&t)
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(18.))
                    .py(px(12.))
                    .child(kit::avatar(a.index, 30., None, &t))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().flex().items_center().gap(px(6.)).child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(a.cfg.role.clone())).when(lead, |d| d.child(kit::chip("Lead", Tone::Warning, Some("crown"), &t))))
                            .child(div().text_size(px(11.5)).text_color(t.ink_3).truncate().child(format!("{} · {}", a.cfg.provider, a.cfg.model))),
                    )
                    .child(status_chip(a, &t))
                    .child(div().w(px(3.)).h(px(22.)).rounded_full().bg(color)),
            )
            .when_some(a.todos.clone(), |d, todos| d.child(render_todos(&todos, &t)))
            .child(kit::divider(&t))
            .child(
                div()
                    .id(scroll_id)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
    }

    fn render_item(&self, agent: &str, ri: RenderItem<'_>, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx).clone();
        match ri {
            RenderItem::Group { id, verb, items, duration_ms } => {
                let target = match &items[0].kind {
                    ItemKind::Tool { target, .. } => target.clone(),
                    _ => String::new(),
                };
                tool_row(
                    SharedString::from(format!("g-{agent}-{id}")),
                    "check",
                    t.tones.success.1,
                    group_label(&verb, items.len(), if items.len() == 1 { &target } else { "" }),
                    String::new(),
                    tool_dur(Some(duration_ms)),
                    &t,
                    cx,
                    None,
                )
                .into_any_element()
            }
            RenderItem::One(it) => self.render_one(agent, it, cx),
        }
    }

    fn render_one(&self, agent: &str, it: &Item, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx).clone();
        let key = |p: &str| SharedString::from(format!("{p}-{agent}-{}", it.id));
        match &it.kind {
            ItemKind::Text { text, streaming } => {
                let md = TextView::markdown(key("md"), text.clone()).selectable(true).text_size(px(14.)).text_color(t.ink);
                div()
                    .relative()
                    .child(md)
                    .when(*streaming, |d| d.child(div().mt(px(2.)).w(px(8.)).h(px(15.)).rounded(px(2.)).bg(t.accent).with_animation(key("caret"), Animation::new(std::time::Duration::from_millis(1000)).repeat(), |d, v| d.opacity(if v < 0.5 { 1.0 } else { 0.25 }))))
                    .into_any_element()
            }
            ItemKind::Tool { verb, target, status, duration_ms, live, outcome, error, .. } => {
                let (ic, color) = match status {
                    ToolStatus::Running => ("loader-circle", t.tones.info.1),
                    ToolStatus::Ok => ("check", t.tones.success.1),
                    ToolStatus::Fail => ("x", t.tones.danger.1),
                };
                let live_lines = live.as_ref().map(|l| l.iter().rev().take(6).rev().cloned().collect::<Vec<_>>());
                let extra = error.clone().or_else(|| outcome.clone());
                tool_row(key("tool"), ic, color, verb.clone(), target.clone(), tool_dur(*duration_ms), &t, cx, Some(*status == ToolStatus::Running))
                    .when_some(live_lines, |d, lines| {
                        d.child(
                            div()
                                .ml(px(26.))
                                .mt(px(6.))
                                .p(px(10.))
                                .rounded(px(10.))
                                .bg(t.raised)
                                .font_family(MONO)
                                .text_size(px(11.5))
                                .text_color(t.ink_3)
                                .children(lines.into_iter().map(|l| div().truncate().child(l))),
                        )
                    })
                    .when_some(extra, |d, e| d.child(div().ml(px(26.)).mt(px(4.)).text_size(px(12.)).text_color(if error.is_some() { t.tones.danger.1 } else { t.ink_3 }).child(e)))
                    .into_any_element()
            }
            ItemKind::Shell { command, ok, duration_ms, outcome, body, lines, exit_code, .. } => {
                let tone = if *ok { Tone::Success } else { Tone::Danger };
                let shown: Vec<String> = body.iter().take(SHELL_LINES).cloned().collect();
                let more = (*lines as usize).saturating_sub(shown.len());
                div()
                    .rounded(px(R_PANEL))
                    .bg(t.raised)
                    .border_1()
                    .border_color(t.line)
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(12.))
                            .py(px(8.))
                            .child(icon("terminal", 14., t.ink_3))
                            .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.5)).text_color(t.ink).child(format!("$ {command}")))
                            .child(kit::chip(
                                match exit_code {
                                    Some(c) if *c != 0 => format!("exit {c}"),
                                    _ => if *ok { "ok".into() } else { "failed".into() },
                                },
                                tone,
                                None,
                                &t,
                            ))
                            .child(kit::caption(fmt_dur(*duration_ms), &t)),
                    )
                    .when(!shown.is_empty(), |d| {
                        d.child(kit::divider(&t)).child(
                            div()
                                .px(px(12.))
                                .py(px(8.))
                                .font_family(MONO)
                                .text_size(px(11.5))
                                .text_color(t.ink_2)
                                .children(shown.into_iter().map(|l| div().min_h(px(16.)).child(l)))
                                .when(more > 0, |d| d.child(div().pt(px(4.)).text_color(t.ink_4).child(format!("… {more} more lines")))),
                        )
                    })
                    .when_some(outcome.clone(), |d, o| d.child(div().px(px(12.)).pb(px(8.)).text_size(px(12.)).text_color(t.ink_3).child(o)))
                    .into_any_element()
            }
            ItemKind::Diff { path, created, added, removed, hunks, more, .. } => render_diff(key("diff"), path, *created, *added, *removed, hunks, *more, &t, cx).into_any_element(),
            ItemKind::Note { tone, text, key_error } => match tone {
                NoteTone::User => div()
                    .flex()
                    .justify_end()
                    .child(div().max_w(relative(0.8)).px(px(14.)).py(px(10.)).rounded(px(18.)).rounded_br(px(6.)).bg(t.sunken).text_size(px(13.5)).child(text.clone()))
                    .into_any_element(),
                NoteTone::Thought => div().flex().gap(px(8.)).child(icon("brain", 13., t.ink_4)).child(div().text_size(px(12.5)).italic().text_color(t.ink_3).child(text.clone())).into_any_element(),
                NoteTone::Step => div().flex().items_center().gap(px(8.)).child(icon("circle-dot", 13., t.accent)).child(div().text_size(px(12.5)).text_color(t.ink_2).child(text.clone())).into_any_element(),
                NoteTone::Info => div().flex().gap(px(8.)).child(icon("info", 13., t.ink_3)).child(div().text_size(px(12.5)).text_color(t.ink_2).child(text.clone())).into_any_element(),
                NoteTone::Warning | NoteTone::Error => {
                    let tn = if *tone == NoteTone::Error { Tone::Danger } else { Tone::Warning };
                    let (bg, ink) = t.tone(tn);
                    div()
                        .flex()
                        .gap(px(10.))
                        .p(px(12.))
                        .rounded(px(14.))
                        .bg(bg)
                        .child(icon(if tn == Tone::Danger { "circle-x" } else { "triangle-alert" }, 15., ink))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .min_w_0()
                                .child(div().text_size(px(12.5)).text_color(ink).child(text.clone()))
                                .when(*key_error, |d| {
                                    d.child(kit::button(key("fixkey"), "Check the provider key").small().on_click(cx.listener(|this, _, _, cx| this.go(super::workspace::Page::Settings, cx))))
                                }),
                        )
                        .into_any_element()
                }
            },
            ItemKind::PlanDone { steps } => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon("list-checks", 14., t.tones.success.1))
                .child(div().text_size(px(12.5)).text_color(t.ink_2).child(format!("Checklist complete · {steps} step{}", if *steps == 1 { "" } else { "s" })))
                .into_any_element(),
            ItemKind::Checks { checks } => render_checks(checks, &t).into_any_element(),
        }
    }

    fn render_summary(&self, s: &TurnSummary, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let (tone, ic, title) = if s.cancelled {
            (Tone::Neutral, "square", "Stopped")
        } else if s.ok {
            (Tone::Success, "circle-check", "Done")
        } else {
            (Tone::Warning, "triangle-alert", "Finished with problems")
        };
        let (bg, ink) = t.tone(tone);
        let mut files = div().flex().flex_col().gap(px(4.));
        for f in s.files.iter().take(8) {
            let p = f.path.clone();
            files = files.child(
                div()
                    .id(SharedString::from(format!("sumf-{}", f.path)))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover))
                    .child(icon("file-text", 13., t.ink_3))
                    .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.)).child(f.path.clone()))
                    .child(div().text_size(px(11.5)).text_color(t.add_ink).child(format!("+{}", f.added)))
                    .child(div().text_size(px(11.5)).text_color(t.del_ink).child(format!("−{}", f.removed)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.go(super::workspace::Page::Files, cx);
                        this.open_file(p.clone(), cx);
                    })),
            );
        }
        let mut next = div().flex().flex_wrap().gap(px(6.));
        for (i, n) in s.next.iter().take(4).enumerate() {
            let text = n.clone();
            next = next.child(
                kit::button(SharedString::from(format!("next-{i}")), n.clone())
                    .small()
                    .icon("arrow-right")
                    .on_click(cx.listener(move |this, _, window, cx| this.set_composer(&text, window, cx))),
            );
        }
        div()
            .mt(px(6.))
            .p(px(16.))
            .rounded(px(R_CARD - 4.))
            .bg(t.raised)
            .border_1()
            .border_color(t.line)
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().size(px(30.)).rounded(px(10.)).bg(bg).flex().items_center().justify_center().child(icon(ic, 15., ink)))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::BOLD).child(title))
                    .child(div().flex_1())
                    .child(kit::caption(format!("{} · {} tokens · {}", fmt_dur(s.duration_ms), fmt_tokens(s.tokens), fmt_cost(s.cost, s.cost_known)), &t)),
            )
            .when(!s.summary.trim().is_empty(), |d| d.child(TextView::markdown("summary-md", s.summary.clone()).text_size(px(13.5)).text_color(t.ink_2)))
            .when(!s.files.is_empty(), |d| d.child(files))
            .when(!s.next.is_empty(), |d| d.child(div().flex().flex_col().gap(px(6.)).child(kit::eyebrow("Next", &t)).child(next)))
            .with_spring("summary-in", spring(motion::BOUNCY, 1.0f32, cx).from(0.0), |d, v| d.opacity(v.clamp(0.0, 1.0)).mt(px(6. + (1.0 - v) * 16.0)))
    }

    /// Pending approvals as cards above the composer: what, who, the diff or command, a
    /// countdown to the core's own deny, and the answers.
    fn render_approvals(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let mut col = div().flex().flex_col().gap(px(8.)).w_full().max_w(px(820.));
        let n = self.s.approvals.len();
        let safe = self.s.approvals.iter().filter(|a| !a.dangerous.unwrap_or(false)).count();
        for (i, req) in self.s.approvals.iter().take(2).enumerate() {
            col = col.child(self.render_approval(req, i, cx));
        }
        if n > 1 {
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(6.))
                    .child(kit::caption(format!("{n} requests waiting"), &t))
                    .when(safe > 1, |d| d.child(kit::button("approve-all", format!("Allow all {safe}")).small().on_click(cx.listener(|this, _, _, cx| this.approve_all(cx))))),
            );
        }
        col
    }

    fn render_approval(&self, req: &ApprovalRequest, i: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let who = self.s.agent(&req.agent_id).map(|a| (a.cfg.role.clone(), a.index)).unwrap_or((req.agent_id.clone(), 0));
        let get = |k: &str| req.input.get(k).and_then(|v| v.as_str()).map(String::from);
        let (verb, target) = match req.tool.as_str() {
            "shell" | "bash" => ("run", get("command").unwrap_or_default()),
            "write_file" => ("write", get("path").unwrap_or_default()),
            "edit" => ("edit", get("path").unwrap_or_default()),
            "web_fetch" => ("fetch", get("url").unwrap_or_default()),
            "web_search" => ("search the web for", get("query").unwrap_or_default()),
            other => (other, String::new()),
        };
        let dangerous = req.dangerous.unwrap_or(false);
        let diff = get("diff").map(|d| parse_unified(&d));
        let id = req.id;
        let now = now_ms();
        let frac = req.expires_at.map(|e| ((e - now) as f32 / 300_000.0).clamp(0.0, 1.0));
        let secs = req.expires_at.map(|e| ((e - now) / 1000).max(0));
        let key = |p: &str| SharedString::from(format!("{p}-{}-{i}", id.unwrap_or(-1)));
        div()
            .w_full()
            .rounded(px(R_CARD))
            .bg(t.card)
            .shadow(t.float())
            .border_1()
            .border_color(if dangerous { t.tones.danger.1.opacity(0.5) } else { t.line })
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(16.))
                    .pt(px(14.))
                    .pb(px(10.))
                    .child(kit::avatar(who.1, 28., None, &t))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(div().flex().items_center().gap(px(6.)).text_size(px(13.5)).child(div().font_weight(FontWeight::SEMIBOLD).child(who.0.clone())).child(div().text_color(t.ink_3).child(format!("wants to {verb}"))))
                            .child(div().font_family(MONO).text_size(px(12.5)).text_color(t.ink).truncate().child(target)),
                    )
                    .when(dangerous, |d| d.child(kit::chip("Check this one", Tone::Danger, Some("shield"), &t)))
                    .when_some(frac.zip(secs), |d, (f, s)| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(kit::countdown_ring(f, 18., t.ink_3, t.sunken))
                                .child(kit::caption(format!("{}:{:02}", s / 60, s % 60), &t))
                                .id(key("cd"))
                                .tooltip(|_, cx| cx.new(|_| kit::Tip("niti denies it on its own when this runs out, so an unattended run never blocks".into())).into()),
                        )
                    }),
            )
            .when_some(diff.filter(|h| !h.is_empty()), |d, hunks| {
                let rows = to_rows(&hunks);
                d.child(div().id(key("adiff")).max_h(px(200.)).overflow_y_scroll().mx(px(12.)).mb(px(10.)).rounded(px(12.)).bg(t.raised).py(px(6.)).children(rows.iter().take(80).map(|r| diff_row(r, &t))))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(16.))
                    .pb(px(14.))
                    .child(kit::button(key("allow"), "Allow").primary().icon("check").on_click(cx.listener(move |this, _, _, cx| this.answer(true, None, id, cx))))
                    .when(!dangerous, |d| d.child(kit::button(key("always"), format!("Always for {}", who.0)).on_click(cx.listener(move |this, _, _, cx| this.answer(true, Some("agent"), id, cx)))))
                    .child(div().flex_1())
                    .child(kit::button(key("tell"), "Deny and say why").ghost().on_click(cx.listener(move |this, _, window, cx| {
                        let text = this.composer_text(cx);
                        if text.trim().is_empty() {
                            this.set_composer("", window, cx);
                            this.toast(Tone::Neutral, "Type what to do instead, then choose Deny and say why again", None, cx);
                        } else {
                            this.set_composer("", window, cx);
                            this.deny_with(id, text, cx);
                        }
                    })))
                    .child(kit::button(key("deny"), "Deny").variant(Variant::Danger).icon("x").on_click(cx.listener(move |this, _, _, cx| this.answer(false, None, id, cx)))),
            )
            .with_spring(key("in"), spring(motion::BOUNCY, 1.0f32, cx).from(0.0), |d, v| d.opacity(v.clamp(0.0, 1.0)).mt(px((1.0 - v) * 24.0)))
    }

    /// The composer: a floating pill that grows with the text, the mode and target on its left,
    /// send (the gradient) or stop on its right.
    fn render_composer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let running = self.running();
        let text = self.composer_text(cx);
        let has_text = !text.trim().is_empty();
        let placeholder = if self.s.goal_status.as_ref().is_some_and(|g| g.live()) {
            "A note for the goal's next round…"
        } else if running {
            "Steer the team: they'll read it at their next step…"
        } else if self.mode == Mode::Plan {
            "Describe a goal to plan; nothing runs until you build it…"
        } else {
            "Ask the team to build something…"
        };
        let target_label = match &self.target {
            Target::Auto => if running { "niti picks".to_string() } else { "The team".to_string() },
            Target::Broadcast => "Everyone working".to_string(),
            Target::Agent(id) => self.s.agent(id).map(|a| a.cfg.role.clone()).unwrap_or(id.clone()),
        };
        let focused = self.composer_focused;
        let hint = if text.starts_with('/') {
            Some(("command", "slash"))
        } else if text.starts_with('!') {
            Some(("runs in the project's shell", "terminal"))
        } else {
            None
        };
        let mode_idx = if self.mode == Mode::Build { 0 } else { 1 };
        let entity = cx.entity().downgrade();
        div()
            .w_full()
            .max_w(px(820.))
            .rounded(px(24.))
            .bg(t.card)
            .shadow(t.float())
            .border_1()
            .border_color(if focused { t.ring.opacity(0.55) } else { t.line })
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(18.))
                    .pt(px(14.))
                    .pb(px(4.))
                    .text_size(px(14.5))
                    .child(Textarea::new(&self.composer).appearance(false).aria_label(placeholder)),
            )
            .when_some(hint, |d, (h, ic)| d.child(div().px(px(18.)).flex().items_center().gap(px(6.)).child(icon(ic, 12., t.ink_3)).child(kit::caption(h, &t))))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .pb(px(10.))
                    .pt(px(4.))
                    .child(kit::segmented(
                        "mode",
                        &[("Build", Some("hammer")), ("Plan", Some("map"))],
                        mode_idx,
                        164.,
                        {
                            let e = entity.clone();
                            move |i, _, cx| {
                                let _ = e.update(cx, |this, cx| {
                                    this.mode = if i == 0 { Mode::Build } else { Mode::Plan };
                                    cx.notify();
                                });
                            }
                        },
                        cx,
                    ))
                    .child(
                        kit::button("target", target_label)
                            .ghost()
                            .small()
                            .icon(if running { "hand" } else { "bot" })
                            .trailing(icon("chevron-down", 12., t.ink_3))
                            .tooltip("Who it goes to: click to cycle")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let mut opts = vec![Target::Auto, Target::Broadcast];
                                opts.extend(this.s.order.iter().cloned().map(Target::Agent));
                                let i = opts.iter().position(|o| *o == this.target).unwrap_or(0);
                                this.target = opts[(i + 1) % opts.len()].clone();
                                cx.notify();
                            })),
                    )
                    .when(running && matches!(self.target, Target::Agent(_) | Target::Auto), |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(kit::switch("interrupt", self.interrupt, {
                                    let e = entity.clone();
                                    move |on, _, cx| {
                                        let _ = e.update(cx, |this, cx| {
                                            this.interrupt = on;
                                            cx.notify();
                                        });
                                    }
                                }, cx))
                                .child(kit::caption("Interrupt now", &t)),
                        )
                    })
                    .child(div().flex_1())
                    .when(self.s.auto, |d| d.child(kit::chip("Auto-approve", Tone::Warning, Some("zap"), &t)))
                    .when(running, |d| d.child(kit::button("stop", "Stop").small().icon("square").tooltip("Stop after the current step  ⌘.").on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))))
                    .child(
                        kit::button("send", "")
                            .icon("arrow-up")
                            .variant(if has_text { Variant::Primary } else { Variant::Secondary })
                            .disabled(!has_text)
                            .tooltip("Send  ⏎")
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}

fn render_todos(todos: &[Todo], t: &Tokens) -> Div {
    let done = todos.iter().filter(|x| x.status == "done").count();
    let mut col = div().flex().flex_col().gap(px(5.)).mx(px(14.)).mb(px(10.)).p(px(12.)).rounded(px(14.)).bg(t.raised);
    col = col.child(div().flex().items_center().justify_between().child(kit::eyebrow("Checklist", t)).child(kit::caption(format!("{done}/{}", todos.len()), t)));
    for td in todos {
        let (ic, color, ink) = match td.status.as_str() {
            "done" => ("circle-check", t.tones.success.1, t.ink_3),
            "doing" => ("circle-dashed", t.tones.info.1, t.ink),
            _ => ("circle", t.ink_4, t.ink_2),
        };
        col = col.child(div().flex().items_center().gap(px(8.)).child(icon(ic, 13., color)).child(div().text_size(px(12.5)).text_color(ink).when(td.status == "done", |d| d.line_through()).child(td.text.clone())));
    }
    col
}

fn render_checks(checks: &[AcceptCheck], t: &Tokens) -> Div {
    let failing = checks.iter().filter(|c| !c.ok).count();
    let (tone, title) = if failing == 0 { (Tone::Success, "niti's checks pass".to_string()) } else { (Tone::Warning, format!("{failing} of niti's checks to fix")) };
    let (bg, ink) = t.tone(tone);
    let mut col = div().flex().flex_col().gap(px(6.)).p(px(14.)).rounded(px(R_PANEL)).bg(t.raised).border_1().border_color(t.line);
    col = col.child(div().flex().items_center().gap(px(8.)).child(div().size(px(24.)).rounded(px(8.)).bg(bg).flex().items_center().justify_center().child(icon("list-checks", 13., ink))).child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(title)));
    let mut sorted: Vec<&AcceptCheck> = checks.iter().collect();
    sorted.sort_by_key(|c| c.ok);
    for c in sorted {
        col = col.child(
            div()
                .flex()
                .gap(px(8.))
                .child(icon(if c.ok { "check" } else { "x" }, 13., if c.ok { t.tones.success.1 } else { t.tones.danger.1 }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(div().flex().items_center().gap(px(6.)).child(div().text_size(px(12.5)).child(c.name.clone())).when(c.grade == "quality", |d| d.child(kit::caption("quality", t))))
                        .when_some(c.detail.clone().filter(|_| !c.ok), |d, det| d.child(div().text_size(px(12.)).text_color(t.ink_3).child(det))),
                ),
        );
    }
    col
}

#[allow(clippy::too_many_arguments)]
fn tool_row(id: SharedString, ic: &'static str, color: Hsla, verb: String, target: String, dur: String, t: &Tokens, cx: &App, running: Option<bool>) -> Div {
    let glyph: AnyElement = if running == Some(true) { kit::spinner(id.clone(), 13., color, cx) } else { icon(ic, 13., color).into_any_element() };
    div().flex().flex_col().child(
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_h(px(22.))
            .child(div().size(px(18.)).flex().items_center().justify_center().child(glyph))
            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(t.ink).child(verb))
            .when(!target.is_empty(), |d| d.child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.)).text_color(t.ink_3).child(target)))
            .when(dur.is_empty(), |d| d.child(div().flex_1()))
            .when(!dur.is_empty(), |d| d.child(kit::caption(dur, t))),
    )
}

fn diff_row(r: &crate::state::diff::Row, t: &Tokens) -> Div {
    let (bg, hi, sign, ink) = match r.kind {
        RowKind::Add => (t.add_bg, t.add_hi, "+", t.add_ink),
        RowKind::Del => (t.del_bg, t.del_hi, "−", t.del_ink),
        RowKind::Ctx => (transparent_black(), transparent_black(), " ", t.ink_3),
        RowKind::Gap => return div().h(px(14.)).mx(px(10.)).flex().items_center().child(div().h(px(1.)).w_full().bg(t.line)),
    };
    let text: AnyElement = match r.hi {
        Some((a, b)) => {
            let chars: Vec<char> = r.text.chars().collect();
            let (pre, mid, post): (String, String, String) = (chars[..a.min(chars.len())].iter().collect(), chars[a.min(chars.len())..b.min(chars.len())].iter().collect(), chars[b.min(chars.len())..].iter().collect());
            div().flex().child(div().child(pre)).child(div().bg(hi).rounded(px(3.)).child(mid)).child(div().child(post)).into_any_element()
        }
        None => div().child(if r.text.is_empty() { " ".to_string() } else { r.text.clone() }).into_any_element(),
    };
    div()
        .flex()
        .bg(bg)
        .font_family(MONO)
        .text_size(px(11.5))
        .line_height(px(18.))
        .child(div().w(px(40.)).flex_none().pr(px(8.)).text_right().text_color(t.ink_4).child(r.n.map(|n| n.to_string()).unwrap_or_default()))
        .child(div().w(px(14.)).flex_none().text_color(ink).child(sign))
        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_color(if r.kind == RowKind::Ctx { t.ink_2 } else { t.ink }).child(text))
}

#[allow(clippy::too_many_arguments)]
fn render_diff(id: SharedString, path: &str, created: bool, added: i64, removed: i64, hunks: &[Hunk], more: i64, t: &Tokens, _cx: &App) -> Stateful<Div> {
    let rows = to_rows(hunks);
    let shown = rows.len().min(DIFF_ROWS);
    let hidden = rows.len() - shown + more.max(0) as usize;
    div()
        .id(id)
        .rounded(px(R_PANEL))
        .bg(t.raised)
        .border_1()
        .border_color(t.line)
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(8.))
                .child(icon(if created { "file-plus" } else { "file-diff" }, 14., t.ink_3))
                .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.5)).text_color(t.ink).child(path.to_string()))
                .when(created, |d| d.child(kit::chip("new", Tone::Violet, None, t)))
                .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(t.add_ink).child(format!("+{added}")))
                .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(t.del_ink).child(format!("−{removed}"))),
        )
        .child(kit::divider(t))
        .child(div().py(px(6.)).children(rows.iter().take(shown).map(|r| diff_row(r, t))))
        .when(hidden > 0, |d| d.child(div().px(px(12.)).pb(px(8.)).child(kit::caption(format!("… {hidden} more lines"), t))))
}
