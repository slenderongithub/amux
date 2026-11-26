//! The pages beside the session: overview, the task board, usage, files, models and settings.
//! Each sits between equal gutters with its column centred, as cards on the ground.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::text::TextView;

use super::kit::{self, icon, motion, spring};
use super::session::status_chip;
use super::theme::{Appearance, MONO, R_PANEL, Tokens, Tone, tokens};
use super::workspace::{Page, Workspace};
use crate::core::types::*;
use crate::state::format::*;
use crate::state::humanize::fmt_dur;
use crate::state::reducer::{AgentStatus, FeedKind, FeedTone};

fn page(id: &str, title: &str, sub: impl Into<SharedString>, t: &Tokens) -> Stateful<Div> {
    div().id(SharedString::from(format!("page-{id}"))).size_full().overflow_y_scroll().child(
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(28.))
            .pt(px(8.))
            .pb(px(16.))
            .child(kit::title(title.to_string(), t))
            .child(div().text_size(px(13.)).text_color(t.ink_3).child(sub.into())),
    )
}

fn column() -> Div {
    div().flex().flex_col().gap(px(16.)).px(px(28.)).pb(px(40.)).w_full().max_w(px(1180.))
}

/// A stat tile: an eyebrow, a big numeral, a quiet line under it.
fn stat(label: &str, value: impl Into<SharedString>, sub: impl Into<SharedString>, t: &Tokens) -> Div {
    kit::card(t).flex_1().min_w(px(170.)).p(px(18.)).flex().flex_col().gap(px(8.)).child(kit::eyebrow(label, t)).child(kit::numeral(value, 30., t)).child(kit::caption(sub, t))
}

fn task_tone(s: TaskStatus) -> (Tone, &'static str, &'static str) {
    match s {
        TaskStatus::Pending => (Tone::Warning, "circle-dashed", "Pending"),
        TaskStatus::InProgress => (Tone::Info, "loader-circle", "In progress"),
        TaskStatus::Done => (Tone::Success, "circle-check", "Done"),
        TaskStatus::Failed => (Tone::Danger, "circle-x", "Failed"),
    }
}

impl Workspace {
    pub fn render_overview(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let s = &self.s;
        let c = s.task_counts();
        let working = s.working().len();
        let progress = (c.done * 100).checked_div(c.total).unwrap_or(if s.summary.is_some() { 100 } else { 0 });
        let dots = 40;
        let filled = (progress * dots) / 100;

        let run = kit::card(&t)
            .flex_1()
            .min_w(px(360.))
            .p(px(20.))
            .flex()
            .gap(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(kit::eyebrow("This run", &t))
                    .child(div().flex().items_end().gap(px(4.)).child(kit::numeral(format!("{progress}"), 48., &t)).child(div().pb(px(6.)).text_size(px(16.)).text_color(t.ink_3).child("%")))
                    .child(kit::caption(if s.active { format!("{working} working · {} of {} tasks done", c.done, c.total) } else if c.total > 0 { format!("{} of {} tasks done", c.done, c.total) } else { "No run yet".into() }, &t)),
            )
            .child(div().flex_1().flex().items_center().justify_end().child(kit::dot_grid(dots, filled, 10, 14., 6., &t)));

        let tokens_total = s.totals.input_tokens + s.totals.output_tokens;
        let stats_row = div()
            .flex()
            .flex_wrap()
            .gap(px(16.))
            .child(run)
            .child(stat("Tokens", fmt_tokens(tokens_total), format!("{} in · {} out", fmt_tokens(s.totals.input_tokens), fmt_tokens(s.totals.output_tokens)), &t))
            .child(stat("Cost", fmt_cost(s.cost, s.cost_known), format!("{} calls", fmt_int(s.totals.calls)), &t))
            .child(stat("Files", s.touched.len().to_string(), format!("{} changed", s.touched.values().filter(|x| !matches!(x, crate::state::reducer::Touch::Read)).count()), &t));

        // The team, as live-activity cards.
        let mut team = div().flex().flex_wrap().gap(px(12.));
        for a in s.ordered() {
            let id = a.id.clone();
            team = team.child(
                kit::card(&t)
                    .id(SharedString::from(format!("ov-{}", a.id)))
                    .w(px(270.))
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .cursor_pointer()
                    .hover(|st| st.shadow(t.float()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(kit::avatar(a.index, 38., (a.status == AgentStatus::Working).then(|| t.agent(a.index)), &t))
                            .child(div().flex().flex_col().min_w_0().flex_1().child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(a.cfg.role.clone())).child(div().text_size(px(11.5)).text_color(t.ink_3).truncate().child(a.cfg.model.clone())))
                            .child(status_chip(a, &t)),
                    )
                    .child(div().h(px(34.)).text_size(px(12.5)).text_color(t.ink_2).line_clamp(2).child(if a.activity.is_empty() { "—".to_string() } else { a.activity.clone() }))
                    .child(div().flex().items_center().gap(px(8.)).child(kit::caption("context", &t)).child(div().flex_1().child(kit::progress(SharedString::from(format!("ovc-{}", a.id)), a.ctx_pct() as f32, 5., cx))).child(kit::caption(format!("{}%", a.ctx_pct().round()), &t)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.focus = Some(id.clone());
                        this.go(Page::Session, cx);
                    })),
            );
        }

        // The conversation between agents, newest first.
        let mut feed = div().flex().flex_col().gap(px(2.));
        if s.feed.is_empty() {
            feed = feed.child(div().py(px(18.)).child(kit::caption("Hand-offs, questions and reviews between agents show here.", &t)));
        }
        for f in s.feed.iter().rev().take(30) {
            let row = match &f.kind {
                FeedKind::Message(m) => {
                    let (tone, ic) = match m.kind.as_str() {
                        "question" => (Tone::Warning, "message-circle-question-mark"),
                        "answer" => (Tone::Success, "check"),
                        "handoff" | "artifact" => (Tone::Info, "arrow-left-right"),
                        "review" => (Tone::Pink, "eye"),
                        _ => (Tone::Violet, "send"),
                    };
                    let (bg, ink) = t.tone(tone);
                    div()
                        .flex()
                        .gap(px(10.))
                        .py(px(8.))
                        .child(div().size(px(26.)).flex_none().rounded(px(8.)).bg(bg).flex().items_center().justify_center().child(icon(ic, 13., ink)))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .min_w_0()
                                .child(div().flex().gap(px(6.)).text_size(px(12.5)).child(div().font_weight(FontWeight::SEMIBOLD).child(m.from.clone())).child(div().text_color(t.ink_3).child("→")).child(div().font_weight(FontWeight::SEMIBOLD).child(m.to.clone())).child(div().text_color(t.ink_3).child(m.subject.clone())))
                                .when(!m.body.trim().is_empty(), |d| d.child(div().text_size(px(12.)).text_color(t.ink_2).line_clamp(3).child(m.body.clone()))),
                        )
                }
                FeedKind::Event { text, tone } => {
                    let tn = match tone {
                        FeedTone::Handoff => Tone::Info,
                        FeedTone::Review => Tone::Pink,
                        FeedTone::Replan => Tone::Warning,
                        FeedTone::Integrate => Tone::Success,
                        FeedTone::Info => Tone::Neutral,
                    };
                    div().flex().items_center().gap(px(10.)).py(px(6.)).child(div().size(px(6.)).mx(px(10.)).rounded_full().bg(t.tone(tn).1)).child(div().text_size(px(12.5)).text_color(t.ink_2).child(text.clone()))
                }
            };
            feed = feed.child(row);
        }

        let mut files = div().flex().flex_col().gap(px(2.));
        let mut touched: Vec<_> = s.touched.iter().filter(|(_, k)| !matches!(k, crate::state::reducer::Touch::Read)).collect();
        touched.sort_by(|a, b| a.0.cmp(b.0));
        if touched.is_empty() {
            files = files.child(div().py(px(18.)).child(kit::caption("Files the agents change show here.", &t)));
        }
        for (p, k) in touched.into_iter().take(16) {
            let path = p.clone();
            files = files.child(
                div()
                    .id(SharedString::from(format!("ovf-{p}")))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|st| st.bg(t.hover))
                    .child(kit::chip(if matches!(k, crate::state::reducer::Touch::Added) { "A" } else { "M" }, if matches!(k, crate::state::reducer::Touch::Added) { Tone::Success } else { Tone::Info }, None, &t))
                    .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.)).child(p.clone()))
                    .when_some(s.locks.get(p).cloned(), |d, who| d.child(kit::chip(format!("{who} writing"), Tone::Warning, Some("lock"), &t)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.go(Page::Files, cx);
                        this.open_file(path.clone(), cx);
                    })),
            );
        }

        page("overview", "Overview", "The whole team at a glance.", &t).child(
            column()
                .child(stats_row)
                .child(div().flex().flex_col().gap(px(10.)).child(kit::eyebrow("Team", &t)).child(team))
                .child(
                    div()
                        .flex()
                        .gap(px(16.))
                        .items_start()
                        .child(kit::card(&t).flex_1().min_w_0().child(kit::card_header("Conversation", &t)).child(kit::card_body().child(feed)))
                        .child(kit::card(&t).w(px(380.)).flex_none().child(kit::card_header("Changed files", &t)).child(kit::card_body().child(files))),
                ),
        )
    }

    pub fn render_tasks(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let s = &self.s;
        let c = s.task_counts();
        let mut board = div().flex().gap(px(14.)).items_start();
        for status in [TaskStatus::Pending, TaskStatus::InProgress, TaskStatus::Done, TaskStatus::Failed] {
            let (tone, ic, name) = task_tone(status);
            let tasks: Vec<&crate::core::types::Task> = s.tasks.iter().filter(|x| x.status == status).collect();
            let mut col = div().flex().flex_col().gap(px(10.)).flex_1().min_w(px(220.)).p(px(10.)).rounded(px(20.)).bg(t.sunken.opacity(0.55));
            col = col.child(div().flex().items_center().justify_between().px(px(6.)).py(px(4.)).child(kit::chip(name, tone, Some(ic), &t)).child(kit::caption(tasks.len().to_string(), &t)));
            for task in tasks {
                let who = task.assigned_to.clone().or(task.role.clone()).unwrap_or_default();
                let idx = s.agent(&who).map(|a| a.index);
                let deps = task.depends_on.clone().unwrap_or_default();
                let tid = task.id.clone();
                let reassign_to: Vec<String> = s.order.iter().filter(|o| **o != who).cloned().collect();
                col = col.child(
                    kit::card(&t)
                        .id(SharedString::from(format!("task-{}", task.id)))
                        .p(px(14.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(div().flex().items_center().justify_between().child(div().font_family(MONO).text_size(px(11.)).text_color(t.ink_3).child(task.id.clone())).when(task.attempts.unwrap_or(0) > 1, |d| d.child(kit::caption(format!("try {}", task.attempts.unwrap_or(0)), &t))))
                        .child(div().text_size(px(13.)).text_color(t.ink).line_clamp(4).child(task.description.clone()))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .when_some(idx, |d, i| d.child(kit::avatar(i, 22., None, &t)))
                                .child(div().flex_1().text_size(px(12.)).text_color(t.ink_2).child(who.clone()))
                                .when(!deps.is_empty(), |d| d.child(kit::chip(format!("after {}", deps.join(", ")), Tone::Neutral, Some("git-branch"), &t))),
                        )
                        .when(status == TaskStatus::Pending && !reassign_to.is_empty(), |d| {
                            let next = reassign_to[0].clone();
                            d.child(kit::button(SharedString::from(format!("re-{}", task.id)), format!("Give to {next}")).small().ghost().icon("arrow-left-right").on_click(cx.listener(move |this, _, _, cx| {
                                let (tid, next) = (tid.clone(), next.clone());
                                this.call(cx, move |api| api.reassign(&tid, &next), |this, r, cx| {
                                    if let Err(e) = r {
                                        this.toast(Tone::Danger, e.to_string(), None, cx);
                                    }
                                });
                            })))
                        })
                        .with_spring(SharedString::from(format!("task-in-{}-{:?}", task.id, status)), spring(motion::BOUNCY, 1.0f32, cx).from(0.0), |d, v| d.opacity(v.clamp(0.0, 1.0)).mt(px((1.0 - v) * 12.0))),
                );
            }
            board = board.child(col);
        }
        let sub = if c.total == 0 { "Plan a goal and its tasks land here.".to_string() } else { format!("{} tasks · {} done · {} running", c.total, c.done, c.running) };
        page("tasks", "Tasks", sub, &t).child(column().child(board))
    }

    pub fn render_usage(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let s = &self.s;
        let mut per_agent = div().flex().flex_col().gap(px(12.));
        let max = s.ordered().map(|a| a.usage.input_tokens + a.usage.output_tokens).fold(1.0f64, f64::max);
        for a in s.ordered() {
            let total = a.usage.input_tokens + a.usage.output_tokens;
            per_agent = per_agent.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(kit::avatar(a.index, 26., None, &t))
                    .child(div().w(px(120.)).text_size(px(13.)).font_weight(FontWeight::MEDIUM).truncate().child(a.cfg.role.clone()))
                    .child(div().flex_1().child(kit::progress(SharedString::from(format!("use-{}", a.id)), (total / max * 100.0) as f32, 8., cx)))
                    .child(div().w(px(70.)).text_right().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(fmt_tokens(total)))
                    .child(div().w(px(90.)).text_right().child(kit::caption(format!("{} calls", fmt_int(a.usage.calls)), &t))),
            );
        }
        let mut limits = div().flex().flex_wrap().gap(px(8.));
        for r in &s.rate_limits {
            let text = match (r.remaining_tokens, r.remaining_requests) {
                (Some(tk), Some(rq)) => format!("{} · {} tokens, {} requests left", r.provider, fmt_tokens(tk), fmt_int(rq)),
                (Some(tk), None) => format!("{} · {} tokens left", r.provider, fmt_tokens(tk)),
                (None, Some(rq)) => format!("{} · {} requests left", r.provider, fmt_int(rq)),
                _ => r.provider.clone(),
            };
            limits = limits.child(kit::chip(text, Tone::Neutral, Some("gauge"), &t));
        }

        // All time: a heatmap of the last 26 weeks, as dots.
        let history: AnyElement = match &self.stats {
            None => div().py(px(30.)).flex().justify_center().child(kit::spinner("stats-spin", 16., t.ink_3, cx)).into_any_element(),
            Some(st) => {
                let days: Vec<&DayStat> = st.per_day.iter().rev().take(26 * 7).collect::<Vec<_>>().into_iter().rev().collect();
                let peak = days.iter().map(|d| d.tokens).fold(1.0f64, f64::max);
                let mut grid = div().flex().gap(px(4.));
                for week in days.chunks(7) {
                    let mut col = div().flex().flex_col().gap(px(4.));
                    for d in week {
                        let f = (d.tokens / peak) as f32;
                        let color = if d.tokens <= 0.0 { t.sunken } else { kit::lerp_grad(&t.grad, 1.0 - f).opacity(0.35 + 0.65 * f) };
                        col = col.child(div().id(SharedString::from(format!("day-{}", d.date))).size(px(12.)).rounded_full().bg(color).tooltip({
                            let tip: SharedString = format!("{} · {} tokens", d.date, fmt_tokens(d.tokens)).into();
                            move |_, cx| cx.new(|_| kit::Tip(tip.clone())).into()
                        }));
                    }
                    grid = grid.child(col);
                }
                let mut models = div().flex().flex_col().gap(px(6.));
                let mut pm = st.per_model.clone();
                pm.sort_by(|a, b| (b.in_tokens + b.out_tokens).total_cmp(&(a.in_tokens + a.out_tokens)));
                for m in pm.iter().take(8) {
                    models = models.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.)).child(m.name.clone()))
                            .child(kit::caption(format!("{} msgs", fmt_int(m.msgs)), &t))
                            .child(div().w(px(70.)).text_right().text_size(px(12.5)).child(fmt_tokens(m.in_tokens + m.out_tokens)))
                            .child(div().w(px(70.)).text_right().text_size(px(12.5)).text_color(t.ink_2).child(if m.priced { fmt_cost(m.usd, true) } else { "—".into() })),
                    );
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(16.))
                            .child(stat("All time", fmt_tokens(st.in_tokens + st.out_tokens), format!("{} sessions", fmt_int(st.sessions)), &t))
                            .child(stat("Spent", fmt_cost(st.total_usd, st.cost_complete), if st.cost_complete { "every model priced".to_string() } else { "some models unpriced".to_string() }, &t))
                            .child(stat("Longest session", fmt_dur(st.longest_session_ms as i64), "start to finish", &t)),
                    )
                    .child(kit::card(&t).child(kit::card_header("Last 26 weeks", &t)).child(kit::card_body().child(grid)))
                    .child(kit::card(&t).child(kit::card_header("By model", &t)).child(kit::card_body().child(models)))
                    .into_any_element()
            }
        };

        page("usage", "Usage", format!("This session: {} tokens · {}", fmt_tokens(s.totals.input_tokens + s.totals.output_tokens), fmt_cost(s.cost, s.cost_known)), &t).child(
            column()
                .child(kit::card(&t).child(kit::card_header("By agent", &t)).child(kit::card_body().child(per_agent)))
                .when(!s.rate_limits.is_empty(), |d| d.child(limits))
                .child(history),
        )
    }

    pub fn render_files(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let list: AnyElement = match &self.files {
            None => div().p(px(20.)).child(kit::spinner("files-spin", 16., t.ink_3, cx)).into_any_element(),
            Some(files) => {
                let mut col = div().flex().flex_col().gap(px(1.));
                for f in files.iter().take(1500) {
                    let on = self.open_file.as_ref().is_some_and(|(p, _)| p == f);
                    let mark = self.s.touched.get(f).copied();
                    let path = f.clone();
                    let depth = f.matches('/').count();
                    col = col.child(
                        div()
                            .id(SharedString::from(format!("file-{f}")))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .pl(px(8. + depth as f32 * 10.))
                            .pr(px(8.))
                            .py(px(4.))
                            .rounded(px(8.))
                            .cursor_pointer()
                            .when(on, |d| d.bg(t.sunken))
                            .when(!on, |d| d.hover(|st| st.bg(t.hover)))
                            .child(icon("file-text", 13., t.ink_3))
                            .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).child(basename(f)))
                            .when_some(mark.filter(|m| !matches!(m, crate::state::reducer::Touch::Read)), |d, m| {
                                d.child(div().size(px(6.)).rounded_full().bg(if matches!(m, crate::state::reducer::Touch::Added) { t.tones.success.1 } else { t.tones.info.1 }))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| this.open_file(path.clone(), cx))),
                    );
                }
                col.into_any_element()
            }
        };
        let viewer: AnyElement = match &self.open_file {
            None => kit::empty("file-text", "Pick a file", "Files the agents changed are marked with a dot.", &t).into_any_element(),
            Some((path, Ok(content))) => {
                let changed = self.s.changed_lines.get(path).cloned().unwrap_or_default();
                let locked = self.s.locks.get(path).cloned();
                let mut lines = div().flex().flex_col().py(px(8.));
                for (i, l) in content.lines().take(4000).enumerate() {
                    let n = i as i64 + 1;
                    let ch = changed.binary_search(&n).is_ok();
                    lines = lines.child(
                        div()
                            .flex()
                            .font_family(MONO)
                            .text_size(px(12.))
                            .line_height(px(19.))
                            .when(ch, |d| d.bg(t.add_bg))
                            .child(div().w(px(3.)).flex_none().h_full().when(ch, |d| d.bg(t.tones.success.1)))
                            .child(div().w(px(46.)).flex_none().pr(px(10.)).text_right().text_color(t.ink_4).child(n.to_string()))
                            .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_color(t.ink).child(if l.is_empty() { " ".to_string() } else { l.replace('\t', "    ") })),
                    );
                }
                let is_md = path.ends_with(".md");
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(16.))
                            .py(px(12.))
                            .child(icon("file-text", 14., t.ink_3))
                            .child(div().flex_1().font_family(MONO).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(path.clone()))
                            .when(!changed.is_empty(), |d| d.child(kit::chip(format!("{} lines changed", changed.len()), Tone::Success, None, &t)))
                            .when_some(locked, |d, who| d.child(kit::chip(format!("{who} is writing"), Tone::Warning, Some("lock"), &t))),
                    )
                    .child(kit::divider(&t))
                    .child(
                        div().id("file-view").flex_1().min_h_0().overflow_y_scroll().child(if is_md {
                            div().p(px(20.)).child(TextView::markdown("file-md", content.clone()).text_size(px(14.)).text_color(t.ink)).into_any_element()
                        } else {
                            lines.into_any_element()
                        }),
                    )
                    .into_any_element()
            }
            Some((path, Err(e))) => kit::empty("circle-alert", format!("Couldn't open {path}"), e.clone(), &t).into_any_element(),
        };
        div().size_full().flex().gap(px(14.)).pl(px(4.)).pr(px(20.)).pb(px(12.)).child(
            kit::card(&t).w(px(300.)).flex_none().h_full().flex().flex_col().child(kit::card_header("Files", &t)).child(div().id("file-list").flex_1().min_h_0().overflow_y_scroll().px(px(8.)).pb(px(10.)).child(list)),
        ).child(kit::card(&t).flex_1().min_w_0().h_full().overflow_hidden().child(viewer))
    }

    pub fn render_models(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let device: AnyElement = match &self.device {
            None => div().into_any_element(),
            Some(d) => div()
                .flex()
                .flex_wrap()
                .gap(px(16.))
                .child(stat("This Mac", if d.device.chip.is_empty() { "—".into() } else { d.device.chip.clone() }, format!("{} memory", fmt_bytes(d.device.total_memory)), &t))
                .child(stat("For models", fmt_bytes(d.device.gpu_budget), "usable by a model at once", &t))
                .child(stat("On disk", fmt_bytes(d.disk_usage), short_path(&d.models_dir), &t))
                .child(stat("MLX", if d.mlx.installed { "Installed".into() } else if d.mlx.supported { "Not yet".to_string() } else { "Not here".into() }, if d.mlx.supported { "Apple's engine, for MLX models" } else { "needs Apple Silicon" }, &t))
                .into_any_element(),
        };
        let mut list = div().flex().flex_col().gap(px(10.));
        // Downloads in flight first: their progress arrives on the event stream.
        for dl in self.s.downloads.values().filter(|d| matches!(d.state.as_str(), "queued" | "downloading" | "verifying")) {
            let pct = if dl.total > 0.0 { dl.received / dl.total * 100.0 } else { 0.0 };
            let id = dl.id.clone();
            list = list.child(
                kit::card(&t)
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(div().flex().items_center().gap(px(10.)).child(icon("download", 15., t.accent)).child(div().flex_1().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child(format!("{} · {}", dl.repo, dl.quant))).child(kit::caption(fmt_eta(dl.total - dl.received, dl.bytes_per_sec), &t)).child(
                        kit::button(SharedString::from(format!("dlx-{}", dl.id)), "Cancel").small().ghost().on_click(cx.listener(move |this, _, _, cx| {
                            let id = id.clone();
                            this.call(cx, move |api| api.cancel_download(&id), |_, _, _| {});
                        })),
                    ))
                    .child(kit::progress(SharedString::from(format!("dl-{}", dl.id)), pct as f32, 8., cx))
                    .child(kit::caption(format!("{} of {} · {}/s", fmt_bytes(dl.received), fmt_bytes(dl.total), fmt_bytes(dl.bytes_per_sec)), &t)),
            );
        }
        match &self.installed {
            None => list = list.child(div().p(px(20.)).child(kit::spinner("models-spin", 16., t.ink_3, cx))),
            Some((models, _)) if models.is_empty() => list = list.child(kit::card(&t).child(kit::empty("cpu", "No models on this Mac yet", "Download one from the setup's model picker, or add one LM Studio already has. The full catalog comes to this page next.", &t))),
            Some((models, _)) => {
                for m in models {
                    let rt = self.s.runtime.get(&m.id);
                    let verdict = m.probe.as_ref().map(|p| match p.verdict.as_str() {
                        "ready" => ("Ready", Tone::Success),
                        "partial" => ("Partly ready", Tone::Warning),
                        _ => ("Chat only", Tone::Neutral),
                    });
                    let id = m.id.clone();
                    let id2 = m.id.clone();
                    list = list.child(
                        kit::card(&t)
                            .p(px(16.))
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .child(div().size(px(40.)).rounded(px(12.)).bg(t.tone(Tone::Violet).0).flex().items_center().justify_center().child(icon("cpu", 18., t.tone(Tone::Violet).1)))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().flex().items_center().gap(px(8.)).child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).truncate().child(m.repo.clone())).child(kit::chip(m.quant.clone(), Tone::Neutral, None, &t)).when_some(verdict, |d, (v, tn)| d.child(kit::chip(v, tn, None, &t))))
                                    .child(kit::caption(
                                        format!(
                                            "{} · {} params · {}{}",
                                            fmt_bytes(m.bytes),
                                            fmt_params(m.params),
                                            m.format.clone().unwrap_or_else(|| "gguf".into()).to_uppercase(),
                                            m.last_used.map(|u| format!(" · used {}", fmt_ago(u, now_ms()))).unwrap_or_default()
                                        ),
                                        &t,
                                    )),
                            )
                            .when_some(rt.filter(|r| r.state != "stopped"), |d, r| d.child(kit::chip(r.state.clone(), if r.state == "ready" { Tone::Success } else { Tone::Info }, None, &t)))
                            .when(rt.is_some_and(|r| r.state == "ready"), |d| {
                                d.child(kit::button(SharedString::from(format!("unload-{}", m.id)), "Unload").small().ghost().on_click(cx.listener(move |this, _, _, cx| {
                                    let id = id.clone();
                                    this.call(cx, move |api| api.unload_model(&id), |_, _, _| {});
                                })))
                            })
                            .child(kit::button(SharedString::from(format!("check-{}", m.id)), "Check again").small().ghost().icon("refresh-cw").on_click(cx.listener(move |this, _, _, cx| {
                                let id = id2.clone();
                                this.call(cx, move |api| api.check_model(&id), |this, r, cx| match r {
                                    Ok(_) => {
                                        this.toast(Tone::Success, "Checked", None, cx);
                                        this.go(Page::Models, cx);
                                    }
                                    Err(e) => this.toast(Tone::Danger, e.to_string(), None, cx),
                                });
                            }))),
                    );
                }
            }
        }
        page("models", "Models", "Open models that run on this Mac, on niti's own engines.", &t).child(column().child(device).child(list))
    }

    pub fn render_settings(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx).clone();
        let prefs = super::app::prefs(cx).clone();
        let appearance_idx = match prefs.appearance {
            Appearance::System => 0,
            Appearance::Light => 1,
            Appearance::Dark => 2,
        };
        let entity = cx.entity().downgrade();
        let _ = window;
        let row = |title_text: &str, sub: &str, control: AnyElement| {
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .py(px(12.))
                .child(div().flex().flex_col().gap(px(2.)).flex_1().child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child(title_text.to_string())).child(kit::caption(sub.to_string(), &t)))
                .child(control)
        };

        let appearance = kit::card(&t).child(kit::card_header("Appearance", &t)).child(
            kit::card_body()
                .child(row(
                    "Theme",
                    "Follow the system, or pick one.",
                    kit::segmented(
                        "appearance",
                        &[("System", Some("monitor")), ("Light", Some("sun")), ("Dark", Some("moon"))],
                        appearance_idx,
                        270.,
                        {
                            let e = entity.clone();
                            move |i, w, cx| {
                                let a = [Appearance::System, Appearance::Light, Appearance::Dark][i];
                                let _ = e.update(cx, |this, cx| this.set_appearance(a, Some(w), cx));
                            }
                        },
                        cx,
                    )
                    .into_any_element(),
                ))
                .child(kit::divider(&t))
                .child(row(
                    "Reduce motion",
                    "Springs jump to where they're going and nothing loops.",
                    kit::switch("rm", prefs.reduce_motion, {
                        let e = entity.clone();
                        move |on, _, cx| {
                            let _ = e.update(cx, |this, cx| this.set_reduce_motion(on, cx));
                        }
                    }, cx)
                    .into_any_element(),
                )),
        );

        let s = &self.s;
        let behaviour = kit::card(&t).child(kit::card_header("Agents", &t)).child(
            kit::card_body()
                .child(row(
                    "Auto-approve",
                    "Writes and commands run without asking. Web calls and dangerous commands still ask.",
                    kit::switch("auto", s.auto, {
                        let e = entity.clone();
                        move |on, _, cx| {
                            let _ = e.update(cx, |this, cx| this.set_auto(on, cx));
                        }
                    }, cx)
                    .into_any_element(),
                ))
                .child(kit::divider(&t))
                .child(row(
                    "Thinking",
                    "Models that can reason out loud do so before they act.",
                    kit::switch("thinking", s.settings.thinking_mode, {
                        let e = entity.clone();
                        move |on, _, cx| {
                            let _ = e.update(cx, |this, cx| this.set_setting("thinkingMode", on, cx));
                        }
                    }, cx)
                    .into_any_element(),
                ))
                .child(kit::divider(&t))
                .child(row(
                    "Compact automatically",
                    "Summarise a long conversation before it fills an agent's context.",
                    kit::switch("compact", s.settings.auto_compact, {
                        let e = entity.clone();
                        move |on, _, cx| {
                            let _ = e.update(cx, |this, cx| this.set_setting("autoCompact", on, cx));
                        }
                    }, cx)
                    .into_any_element(),
                ))
                .child(kit::divider(&t))
                .child(row(
                    "Project instructions",
                    "Agents follow the project's own CLAUDE.md, AGENTS.md and similar files.",
                    kit::switch("instr", s.prefs.project_instructions, {
                        let e = entity.clone();
                        move |on, _, cx| {
                            let _ = e.update(cx, |this, cx| this.set_setting("projectInstructions", on, cx));
                        }
                    }, cx)
                    .into_any_element(),
                )),
        );

        let mut team = div().flex().flex_col();
        for (i, a) in s.ordered().enumerate() {
            if i > 0 {
                team = team.child(kit::divider(&t));
            }
            team = team.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .py(px(10.))
                    .child(kit::avatar(a.index, 30., None, &t))
                    .child(div().flex().flex_col().flex_1().min_w_0().child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child(a.cfg.role.clone())).child(kit::caption(format!("{} · {}", a.cfg.provider, a.cfg.model), &t)))
                    .when(a.cfg.is_lead(), |d| d.child(kit::chip("Lead", Tone::Warning, Some("crown"), &t)))
                    .when_some(a.cfg.profile.clone(), |d, p| d.child(kit::chip(if p == "local" { "On this Mac" } else { "Cloud" }, Tone::Neutral, None, &t))),
            );
        }
        let team_card = kit::card(&t).child(kit::card_header("Team", &t)).child(kit::card_body().child(team).child(div().pt(px(8.)).child(kit::caption("Change models with /model <agent> <provider/model>, or the TUI's team picker. The team builder comes to this page next.", &t))));

        let mut keys = div().flex().flex_col();
        match (&self.providers, &self.credentials) {
            (Some(p), Some(creds)) => {
                for (i, prov) in p.byok.iter().enumerate() {
                    let has = creds.iter().any(|c| c.provider == prov.id);
                    if i > 0 {
                        keys = keys.child(kit::divider(&t));
                    }
                    let pid = prov.id.clone();
                    keys = keys.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .py(px(9.))
                            .child(icon("key-round", 14., if has { t.tones.success.1 } else { t.ink_4 }))
                            .child(div().flex_1().text_size(px(13.)).child(prov.label.clone()))
                            .child(if has { kit::chip("Key saved", Tone::Success, Some("check"), &t) } else { kit::chip("No key", Tone::Neutral, None, &t) })
                            .when(has, |d| {
                                d.child(kit::button(SharedString::from(format!("rmkey-{pid}")), "Remove").small().ghost().on_click(cx.listener(move |this, _, _, cx| {
                                    let pid = pid.clone();
                                    this.call(cx, move |api| api.remove_credential(&pid), |this, r, cx| match r {
                                        Ok(_) => this.go(Page::Settings, cx),
                                        Err(e) => this.toast(Tone::Danger, e.to_string(), None, cx),
                                    });
                                })))
                            }),
                    );
                }
            }
            _ => keys = keys.child(div().py(px(12.)).child(kit::spinner("keys-spin", 14., t.ink_3, cx))),
        }
        let keys_card = kit::card(&t).child(kit::card_header("Providers", &t)).child(kit::card_body().child(keys).child(div().pt(px(8.)).child(kit::caption("Add a key with /api, or in the TUI. Keys live in the keychain, shared with the terminal app.", &t))));

        let mut integrations = div().flex().flex_wrap().gap(px(8.));
        for m in &s.mcp {
            integrations = integrations.child(kit::chip(format!("{} · {} tools", m.name, m.tools), Tone::Violet, Some("wrench"), &t));
        }
        for l in &s.lsp {
            integrations = integrations.child(kit::chip(format!("{} {}", l.name, if l.running { "running" } else { "idle" }), if l.running { Tone::Success } else { Tone::Neutral }, Some("brain"), &t));
        }
        if s.mcp.is_empty() && s.lsp.is_empty() {
            integrations = integrations.child(kit::caption("No MCP servers or language servers in this project.", &t));
        }

        let about = kit::card(&t).child(kit::card_header("niti-core", &t)).child(
            kit::card_body()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().flex_1().child(kit::mono(crate::core::process::core_label(), &t)))
                .child(kit::button("restart", "Restart core").small().icon("rotate-ccw").on_click(cx.listener(|this, _, _, cx| this.restart_core(cx))))
                .child(kit::button("close", "Close project").small().ghost().icon("power").on_click(cx.listener(|this, _, _, cx| this.close(cx)))),
        );

        page("settings", "Settings", "Shared with the terminal app: change it in either.", &t).child(
            column()
                .max_w(px(760.))
                .child(appearance)
                .child(behaviour)
                .child(team_card)
                .child(keys_card)
                .child(kit::card(&t).child(kit::card_header("Integrations", &t)).child(kit::card_body().child(integrations)))
                .child(about)
                .child(div().h(px(R_PANEL))),
        )
    }
}
