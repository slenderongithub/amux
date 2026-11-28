//! Tokens (niti-app/.../features/tokens/tokens-page.tsx): this session (totals, per agent, the
//! context windows, rate limits, runs) and all time (totals, streaks, a year of activity, the last
//! 90 days, the favourite model, per model).

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::Sizable as _;

use super::kit::{self, ic};
use super::theme::{MONO, R_LG, Tokens, tint, tokens};
use super::workspace::Workspace;
use crate::core::types::{DayStat, Stats};
use crate::state::format::{fmt_ago, fmt_cost, fmt_int, fmt_tokens};
use crate::state::humanize::{fmt_dur, truncate};
use crate::state::stats;

#[derive(Default)]
pub struct TokensUi {
    pub all_time: bool,
    pub stats: Option<Result<Stats, String>>,
    loading: bool,
    /// The heatmap's hovered day (days since the epoch) and its measured width.
    pub hover_day: Option<i64>,
    pub heat_w: std::rc::Rc<std::cell::Cell<f32>>,
}

pub fn load(w: &mut Workspace, cx: &mut Context<Workspace>) {
    w.tok.loading = true;
    w.call(cx, |api| api.stats(), |w, r, cx| {
        w.tok.loading = false;
        w.tok.stats = Some(r.map_err(|e| e.to_string()));
        cx.notify();
    });
}

fn chart(t: &Tokens, i: usize) -> Hsla {
    [t.primary, t.agents[4], t.agents[2], t.agents[3], t.agents[1]][i % 5]
}

pub fn render(w: &mut Workspace, _window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    let t = tokens(cx).clone();
    let all = w.tok.all_time;
    let me = cx.entity().downgrade();
    let tabs = kit::segmented(
        "tok-tab",
        &[("This session", None), ("All time", None)],
        if all { 1 } else { 0 },
        210.,
        move |i, _, cx| {
            let _ = me.update(cx, |w, cx| {
                w.tok.all_time = i == 1;
                if i == 1 && w.tok.stats.is_none() {
                    load(w, cx);
                }
                cx.notify();
            });
        },
        cx,
    );
    let (outer, inner) = kit::page("tokens-page", false);
    let inner = inner.child(kit::page_header("Tokens", None, Some("coins"), Some(tabs.into_any_element()), &t));
    let inner = if all {
        if w.tok.stats.is_none() && !w.tok.loading {
            load(w, cx);
        }
        all_time(w, inner, cx)
    } else {
        session(w, inner, cx)
    };
    outer.child(inner).into_any_element()
}

fn tiles(row: Vec<Div>) -> Div {
    let mut d = div().flex().gap(px(16.));
    for x in row {
        d = d.child(x);
    }
    d
}

fn session(w: &mut Workspace, inner: Div, cx: &mut Context<Workspace>) -> Div {
    let t = tokens(cx).clone();
    let s = &w.s;
    let total = s.totals.input_tokens + s.totals.output_tokens;
    let cache_read = if s.totals.cache_read_tokens > 0.0 { s.totals.cache_read_tokens } else { s.ordered().map(|a| a.usage.cache_read_tokens).sum() };
    let cache_share = if s.totals.input_tokens > 0.0 { (cache_read * 100. / s.totals.input_tokens).round() } else { 0. };
    let cost_known = s.cost_known;
    let row = tiles(vec![
        kit::stat_tile("layers", "Total tokens", kit::rolling("t-total", total, fmt_tokens, cx), None, None, &t),
        kit::stat_tile("arrow-down-to-line", "Input", kit::rolling("t-in", s.totals.input_tokens, fmt_tokens, cx), None, None, &t),
        kit::stat_tile("arrow-up-from-line", "Output", kit::rolling("t-out", s.totals.output_tokens, fmt_tokens, cx), None, None, &t),
        kit::stat_tile("database", "Cache read", kit::rolling("t-cache", cache_read, fmt_tokens, cx), Some(if cache_share > 0. { format!("{cache_share}% of input") } else { "no cache hits yet".into() }.into()), None, &t),
        kit::stat_tile("zap", "Model calls", kit::rolling("t-calls", s.totals.calls, fmt_int, cx), None, None, &t),
        kit::stat_tile("coins", "Cost", div().child(fmt_cost(s.cost, cost_known)).into_any_element(), None, Some(t.success), &t),
    ]);

    // By agent: a stacked bar, input and output.
    let agents: Vec<_> = s.ordered().cloned().collect();
    let max = agents.iter().map(|a| a.usage.input_tokens + a.usage.output_tokens).fold(1.0f64, f64::max);
    let by_agent: AnyElement = if total == 0. {
        kit::empty_state("chart", "No calls yet", Some("Usage appears as agents work.".into()), true, &t).into_any_element()
    } else {
        let mut col = div().flex().flex_col().gap(px(14.)).pt(px(4.));
        for a in &agents {
            let (i, o) = (a.usage.input_tokens, a.usage.output_tokens);
            col = col.child(
                div()
                    .id(SharedString::from(format!("bar-{}", a.id)))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(90.)).flex_none().truncate().text_size(px(11.5)).text_color(t.muted_fg).text_right().child(a.cfg.role.clone()))
                    .child(
                        div()
                            .flex_1()
                            .h(px(22.))
                            .flex()
                            .child(div().h_full().rounded_l(px(4.)).bg(chart(&t, 0)).w(relative((i / max) as f32)))
                            .child(div().h_full().rounded_r(px(4.)).bg(chart(&t, 1)).w(relative((o / max) as f32))),
                    )
                    .child(div().w(px(56.)).flex_none().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(fmt_tokens(i + o)))
                    .tooltip(kit::tip(format!("Input  {}\nOutput  {}", fmt_int(i), fmt_int(o)))),
            );
        }
        col = col.child(div().mt(px(4.)).flex().justify_center().gap(px(16.)).text_size(px(11.)).text_color(t.muted_fg).child(div().flex().items_center().gap(px(6.)).child(div().size(px(8.)).rounded(px(2.)).bg(chart(&t, 0))).child("Input")).child(div().flex().items_center().gap(px(6.)).child(div().size(px(8.)).rounded(px(2.)).bg(chart(&t, 1))).child("Output")));
        col.into_any_element()
    };

    let mut ctx = div().flex().flex_col().gap(px(16.));
    for a in &agents {
        let pct = a.ctx_pct() as f32;
        let c = if pct >= 80. { t.destructive } else if pct >= 60. { t.warning } else { t.agent(a.index) };
        ctx = ctx.child(
            div()
                .child(div().mb(px(6.)).flex().min_w_0().items_center().gap(px(8.)).text_size(px(12.5)).child(kit::avatar(a.index, 20., false, false, None, cx)).child(div().truncate().font_weight(FontWeight::MEDIUM).child(a.cfg.role.clone())).child(div().ml_auto().flex_none().font_family(MONO).text_size(px(11.)).text_color(t.muted_fg).child(format!("{} / {}", fmt_tokens(a.usage.last_input), fmt_tokens(a.ctx_limit)))).child(div().w(px(40.)).flex_none().text_right().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(if pct >= 60. { c } else { t.muted_fg }).child(format!("{}%", pct.round()))))
                .child(ctx_dots(pct, c, &t))
                .child(div().mt(px(4.)).flex().gap(px(12.)).text_size(px(11.)).text_color(t.muted_fg).child(format!("{} calls", fmt_int(a.usage.calls))).when(a.usage.cache_read_tokens > 0., |d| d.child(format!("{} cached", fmt_tokens(a.usage.cache_read_tokens)))).when(a.usage.reasoning_tokens > 0., |d| d.child(format!("{} thinking", fmt_tokens(a.usage.reasoning_tokens))))),
        );
    }

    let mut inner = inner.child(tiles(vec![]).child(row)).child(
        div()
            .flex()
            .gap(px(16.))
            .child(kit::section("By agent", None, Some("users"), None, by_agent, false, &t).flex_1().h(px(340.)))
            .child(kit::section("Context windows", Some("Each dot is 2% of a window · compaction starts past the line".into()), Some("gauge"), None, div().id("ctx-scroll").size_full().overflow_y_scroll().child(ctx), false, &t).flex_1().h(px(340.))),
    );

    if !s.rate_limits.is_empty() {
        let mut grid = div().flex().flex_wrap().gap(px(12.));
        for r in &s.rate_limits {
            grid = grid.child(
                div()
                    .w(px(220.))
                    .rounded(px(R_LG - 2.))
                    .border_1()
                    .border_color(t.border)
                    .px(px(12.))
                    .py(px(10.))
                    .text_size(px(12.))
                    .child(div().font_weight(FontWeight::MEDIUM).child(r.provider.clone()))
                    .child(div().mt(px(2.)).flex().gap(px(12.)).text_color(t.muted_fg).when_some(r.remaining_tokens, |d, x| d.child(format!("{} tokens", fmt_tokens(x)))).when_some(r.remaining_requests, |d, x| d.child(format!("{} requests", fmt_int(x))))),
            );
        }
        inner = inner.child(kit::section("Rate limits", None, Some("activity"), None, grid, false, &t));
    }

    let runs: AnyElement = if s.runs.is_empty() {
        div().h(px(160.)).p(px(20.)).child(kit::empty_state("history", "No finished runs yet", Some("Each run appears here with what it took and cost.".into()), true, &t)).into_any_element()
    } else {
        let now = crate::core::types::now_ms();
        let head = div().flex().items_center().h(px(40.)).px(px(20.)).border_b_1().border_color(t.border).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child(div().flex_1().child("Goal")).child(div().w(px(100.)).child("Result")).child(div().w(px(80.)).text_right().child("Time")).child(div().w(px(80.)).text_right().child("Tokens")).child(div().w(px(80.)).text_right().child("Cost"));
        let mut table = div().flex().flex_col().child(head);
        for r in s.runs.iter().rev() {
            let sm = &r.summary;
            let (label, tone) = if sm.cancelled { ("cancelled", None) } else if sm.ok { ("done", Some(t.success)) } else { ("failures", Some(t.warning)) };
            table = table.child(
                div()
                    .flex()
                    .items_center()
                    .min_h(px(52.))
                    .px(px(20.))
                    .border_b_1()
                    .border_color(t.border)
                    .hover(|st| st.bg(t.muted.opacity(0.5)))
                    .child(div().flex().flex_col().flex_1().min_w_0().child(div().truncate().text_size(px(12.5)).child(truncate(&sm.goal, 90))).child(div().text_size(px(11.)).text_color(t.muted_fg).child(fmt_ago(r.at, now))))
                    .child(div().w(px(100.)).child(match tone {
                        Some(c) => kit::badge(label, kit::BadgeKind::Outline, &t).border_color(c.opacity(0.4)).text_color(c),
                        None => kit::badge(label, kit::BadgeKind::Outline, &t),
                    }))
                    .child(div().w(px(80.)).text_right().text_size(px(12.)).child(fmt_dur(sm.duration_ms)))
                    .child(div().w(px(80.)).text_right().font_family(MONO).text_size(px(12.)).child(fmt_tokens(sm.tokens)))
                    .child(div().w(px(80.)).text_right().font_family(MONO).text_size(px(12.)).child(fmt_cost(sm.cost, sm.cost_known))),
            );
        }
        table.into_any_element()
    };
    inner.child(kit::section("Runs", None, Some("history"), None, runs, true, &t))
}

fn all_time(w: &mut Workspace, inner: Div, cx: &mut Context<Workspace>) -> Div {
    let t = tokens(cx).clone();
    let st = match w.tok.stats.clone() {
        None => return inner.child(div().h(px(160.)).flex().items_center().justify_center().child(kit::spinner("stats-load", t.muted_fg, cx))),
        Some(Err(e)) => return inner.child(div().h(px(240.)).child(kit::empty_state("chart", "Couldn't load history", Some(e.into()), false, &t))),
        Some(Ok(s)) => s,
    };
    let today = stats::today();
    let info = stats::streaks(&st.per_day, today);
    let total = st.in_tokens + st.out_tokens;
    let mut models = st.per_model.clone();
    models.sort_by(|a, b| (b.in_tokens + b.out_tokens).total_cmp(&(a.in_tokens + a.out_tokens)));
    let fav = models.first().cloned();
    let max_model = models.iter().map(|m| m.in_tokens + m.out_tokens).fold(1.0f64, f64::max);
    let cost_complete = st.cost_complete;

    let row = tiles(vec![
        kit::stat_tile("layers", "Total tokens", kit::rolling("a-total", total, fmt_tokens, cx), Some(format!("{} in · {} out", fmt_tokens(st.in_tokens), fmt_tokens(st.out_tokens)).into()), None, &t),
        kit::stat_tile("coins", "Spent", div().child(fmt_cost(st.total_usd, cost_complete)).into_any_element(), None, Some(t.success), &t),
        kit::stat_tile("gauge", "Sessions", div().child(fmt_int(st.sessions)).into_any_element(), None, None, &t),
        kit::stat_tile("calendar", "Active days", div().child(fmt_int(info.active_days as f64)).into_any_element(), None, None, &t),
        kit::stat_tile("flame", "Streak", div().child(format!("{}d", info.current)).into_any_element(), Some(format!("longest {}d", info.longest).into()), Some(t.warning), &t),
        kit::stat_tile("timer", "Longest session", div().child(if st.longest_session_ms > 0. { fmt_dur(st.longest_session_ms as i64) } else { "—".into() }).into_any_element(), None, None, &t),
    ]);

    let refresh = Button::new("stats-refresh").ghost().small().icon(ic("refresh")).on_click(cx.listener(|w, _, _, cx| load(w, cx)));
    let heat = heatmap(w, &st.per_day, today, cx);

    // The last 90 days, as an area under a line.
    let map: std::collections::HashMap<String, f64> = st.per_day.iter().map(|d| (d.date.clone(), d.tokens)).collect();
    let last90: Vec<(i64, f64)> = (0..90).map(|i| today - 89 + i).map(|d| (d, *map.get(&stats::key(d)).unwrap_or(&0.))).collect();
    let peak = last90.iter().map(|x| x.1).fold(1.0f64, f64::max);
    let (line_c, grid_c) = (t.primary, t.border);
    let pts = last90.clone();
    let area = canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let (x0, y0, w, h) = (b.origin.x.as_f32() + 44., b.origin.y.as_f32() + 8., b.size.width.as_f32() - 52., b.size.height.as_f32() - 28.);
            for k in 0..=3 {
                let y = y0 + h * k as f32 / 3.;
                let mut g = PathBuilder::stroke(px(1.));
                g.move_to(point(px(x0), px(y)));
                g.line_to(point(px(x0 + w), px(y)));
                if let Ok(p) = g.build() {
                    window.paint_path(p, grid_c);
                }
            }
            let at = |i: usize, v: f64| point(px(x0 + w * i as f32 / 89.), px(y0 + h - h * (v / peak) as f32));
            let mut fillp = PathBuilder::fill();
            fillp.move_to(point(px(x0), px(y0 + h)));
            for (i, (_, v)) in pts.iter().enumerate() {
                fillp.line_to(at(i, *v));
            }
            fillp.line_to(point(px(x0 + w), px(y0 + h)));
            fillp.close();
            if let Ok(p) = fillp.build() {
                window.paint_path(p, line_c.opacity(0.18));
            }
            let mut line = PathBuilder::stroke(px(2.));
            for (i, (_, v)) in pts.iter().enumerate() {
                if i == 0 { line.move_to(at(i, *v)) } else { line.line_to(at(i, *v)) }
            }
            if let Ok(p) = line.build() {
                window.paint_path(p, line_c);
            }
        },
    )
    .size_full();
    let (a, b) = (stats::civil_from_days(today - 89), stats::civil_from_days(today));
    let area_card = div()
        .relative()
        .size_full()
        .child(area)
        .child(div().absolute().left_0().top(px(0.)).w(px(40.)).text_right().text_size(px(11.)).text_color(t.muted_fg).child(fmt_tokens(peak)))
        .child(div().absolute().left_0().bottom(px(14.)).w(px(40.)).text_right().text_size(px(11.)).text_color(t.muted_fg).child("0"))
        .child(div().absolute().bottom_0().left(px(44.)).right(px(8.)).flex().justify_between().text_size(px(11.)).text_color(t.muted_fg).child(format!("{} {}", stats::month_short(a.1), a.2)).child(format!("{} {}", stats::month_short(b.1), b.2)));

    let fav_body: AnyElement = match &fav {
        Some(f) => {
            let metric = |l: &str, v: String| div().flex_1().rounded(px(R_LG - 2.)).bg(t.muted.opacity(0.6)).px(px(12.)).py(px(8.)).child(div().text_size(px(11.)).text_color(t.muted_fg).child(l.to_string())).child(div().truncate().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(v));
            div()
                .size_full()
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(16.))
                .child(div().flex().min_w_0().items_center().gap(px(8.)).child(div().truncate().font_family(MONO).text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(f.name.clone())))
                .child(div().flex().gap(px(12.)).child(metric("Tokens", fmt_tokens(f.in_tokens + f.out_tokens))).child(metric("Messages", fmt_int(f.msgs))).child(metric("Cost", if f.priced { fmt_cost(f.usd, true) } else { "—".into() })))
                .into_any_element()
        }
        None => kit::empty_state("star", "No history yet", None, true, &t).into_any_element(),
    };

    let by_model: AnyElement = if models.is_empty() {
        div().h(px(160.)).p(px(20.)).child(kit::empty_state("chart", "No model calls recorded yet", None, true, &t)).into_any_element()
    } else {
        let head = div().flex().items_center().h(px(40.)).px(px(20.)).gap(px(12.)).border_b_1().border_color(t.border).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child(div().flex_1().child("Model")).child(div().w(relative(0.3)).child("Share")).child(div().w(px(70.)).text_right().child("Input")).child(div().w(px(70.)).text_right().child("Output")).child(div().w(px(80.)).text_right().child("Messages")).child(div().w(px(80.)).text_right().child("Cost"));
        let mut table = div().flex().flex_col().child(head);
        for (i, m) in models.iter().enumerate() {
            table = table.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(44.))
                    .px(px(20.))
                    .border_b_1()
                    .border_color(t.border)
                    .hover(|s| s.bg(t.muted.opacity(0.5)))
                    .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.)).child(m.name.clone()))
                    .child(div().w(relative(0.3)).h(px(6.)).rounded_full().bg(t.muted).overflow_hidden().child(div().h_full().rounded_full().bg(chart(&t, i)).w(relative(((m.in_tokens + m.out_tokens) / max_model) as f32))))
                    .child(div().w(px(70.)).text_right().font_family(MONO).text_size(px(12.)).child(fmt_tokens(m.in_tokens)))
                    .child(div().w(px(70.)).text_right().font_family(MONO).text_size(px(12.)).child(fmt_tokens(m.out_tokens)))
                    .child(div().w(px(80.)).text_right().text_size(px(12.)).child(fmt_int(m.msgs)))
                    .child(div().w(px(80.)).text_right().font_family(MONO).text_size(px(12.)).child(if m.priced { fmt_cost(m.usd, true) } else { "no price".into() }).when(!m.priced, |d| d.text_color(t.muted_fg))),
            );
        }
        table.into_any_element()
    };

    inner
        .child(row)
        .child(kit::section("Activity", None, Some("calendar"), Some(refresh.into_any_element()), heat, false, &t))
        .child(div().flex().gap(px(16.)).child(kit::section("Last 90 days", None, Some("activity"), None, area_card, false, &t).flex_grow(1.4).flex_basis(px(0.)).h(px(300.))).child(kit::section("Favourite model", None, Some("star"), None, fav_body, false, &t).flex_grow(1.).flex_basis(px(0.)).h(px(300.))))
        .child(kit::section("By model", None, Some("chart"), None, by_model, true, &t))
}

/// A year of days, GitHub-style: columns are weeks, rows weekdays, the colour the day's share of
/// the busiest day. It fills its card: the cell size comes from the measured width. Hovering a
/// day lights its week and its weekday and lets the rest fall back, on a spring.
fn heatmap(w: &mut Workspace, per_day: &[DayStat], today: i64, cx: &mut Context<Workspace>) -> AnyElement {
    let t = tokens(cx).clone();
    let map: std::collections::HashMap<String, &DayStat> = per_day.iter().map(|d| (d.date.clone(), d)).collect();
    let mut start = today - 364;
    start -= stats::weekday(start);
    let n_weeks = ((today - start) / 7 + 1) as f32;
    let max = per_day.iter().map(|d| d.tokens).fold(0.0f64, f64::max);
    let level = |v: f64| if v <= 0. { 0 } else if v < max * 0.25 { 1 } else if v < max * 0.5 { 2 } else if v < max * 0.75 { 3 } else { 4 };
    let shades = [t.muted, mix(t.primary, t.muted, 0.28), mix(t.primary, t.muted, 0.5), mix(t.primary, t.muted, 0.74), t.primary];
    let gutter = 32.;
    let avail = (w.tok.heat_w.get() - gutter).max(300.);
    let gap = 3.;
    let cell = ((avail - gap * (n_weeks - 1.)) / n_weeks).clamp(9., 22.);
    let hover = w.tok.hover_day;
    let hover_week = hover.map(|d| (d - start) / 7);
    let hover_wd = hover.map(|d| (d - start) % 7);
    let mut weeks = div().flex().gap(px(gap));
    let mut months = div().relative().ml(px(gutter)).h(px(16.)).text_size(px(10.5)).text_color(t.muted_fg);
    let mut day = start;
    let mut col = 0;
    while day <= today {
        let mut week = div().flex().flex_col().gap(px(gap));
        for _ in 0..7 {
            let k = stats::key(day);
            let (_, m0, dd) = stats::civil_from_days(day);
            if dd == 1 {
                months = months.child(div().absolute().left(px(col as f32 * (cell + gap))).child(stats::month_short(m0)));
            }
            let (tok, msgs) = map.get(&k).map(|d| (d.tokens, d.msgs)).unwrap_or((0., 0.));
            let future = day > today;
            let (y, m, d) = stats::civil_from_days(day);
            let tip = if tok > 0. { format!("{} {d}, {y}  {} tokens · {} messages", stats::month_short(m), fmt_tokens(tok), msgs) } else { format!("{} {d}, {y}  No activity", stats::month_short(m)) };
            let lit = match (hover_week, hover_wd) {
                (Some(hw), Some(hd)) => (day - start) / 7 == hw || (day - start) % 7 == hd,
                _ => true,
            };
            let me_day = day;
            let fg = t.foreground;
            let base = div().id(SharedString::from(format!("hm-{day}"))).size(px(cell)).rounded(px((cell * 0.22).max(2.))).bg(shades[level(tok)]);
            let el: AnyElement = if future {
                base.invisible().into_any_element()
            } else {
                base.tooltip(kit::tip(tip))
                    .hover(move |s| s.border_1().border_color(fg.opacity(0.7)))
                    .on_hover(cx.listener(move |w, on: &bool, _, cx| {
                        let next = if *on { Some(me_day) } else if w.tok.hover_day == Some(me_day) { None } else { w.tok.hover_day };
                        if next != w.tok.hover_day {
                            w.tok.hover_day = next;
                            cx.notify();
                        }
                    }))
                    .with_spring(SharedString::from(format!("hm-o-{me_day}")), kit::spring(kit::motion::SMOOTH, if lit { 1.0f32 } else { 0.3 }, cx), |d, v| d.opacity(v.clamp(0.0, 1.0)))
                    .into_any_element()
            };
            week = week.child(el);
            day += 1;
        }
        weeks = weeks.child(week);
        col += 1;
    }
    let mut legend = div().mt(px(10.)).flex().items_center().justify_end().gap(px(5.)).text_size(px(10.5)).text_color(t.muted_fg).child("Less");
    for c in shades {
        legend = legend.child(div().size(px(10.)).rounded(px(2.5)).bg(c));
    }
    let heat_w = w.tok.heat_w.clone();
    let measure = canvas(move |b, _, _| heat_w.set(b.size.width.as_f32()), |_, _, _, _| {}).absolute().inset_0();
    div()
        .id("heatmap")
        .relative()
        .w_full()
        .child(measure)
        .child(months)
        .child(div().flex().gap(px(gap)).child(div().w(px(gutter - gap)).flex_none().flex().flex_col().justify_between().py(px(cell * 0.6)).text_size(px(10.5)).text_color(t.muted_fg).child("Mon").child("Wed").child("Fri")).child(weeks))
        .child(legend.child("More"))
        .on_hover(cx.listener(|w, on: &bool, _, cx| {
            if !*on && w.tok.hover_day.is_some() {
                w.tok.hover_day = None;
                cx.notify();
            }
        }))
        .into_any_element()
}

fn mix(a: Hsla, b: Hsla, f: f32) -> Hsla {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    Rgba { r: b.r + (a.r - b.r) * f, g: b.g + (a.g - b.g) * f, b: b.b + (a.b - b.b) * f, a: 1.0 }.into()
}

#[allow(dead_code)]
fn unused(t: &Tokens) -> Hsla {
    tint(t.primary, 10.)
}

/// One context window as the reference's dot grid: 50 dots, 2% each; used ones in the agent's
/// colour, and the ones past 80% (where compaction starts) tinted warm while still free.
fn ctx_dots(pct: f32, color: Hsla, t: &super::theme::Tokens) -> Div {
    let used = ((pct / 2.0).round() as usize).min(50);
    let mut row = div().flex().flex_wrap().gap(px(3.));
    for i in 0..50 {
        let c = if i < used { color } else if i >= 40 { t.warning.opacity(0.16) } else { t.foreground.opacity(if t.dark { 0.07 } else { 0.06 }) };
        row = row.child(div().size(px(8.)).rounded(px(2.)).bg(c));
    }
    row
}
