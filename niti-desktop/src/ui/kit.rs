//! niti's own components, on top of gpui-component's shadcn set: Solar icons, the TUI's braille
//! spinner, the agents' avatars (they blink and bob), the wordmark, and the layout system every
//! page is built from (niti-app/src/renderer/src/components/layout.tsx): page gutter 24 · section
//! gap 16 · card padding 20 · header 56 · tiles 104.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::Icon;
use gpui_component::tooltip::Tooltip;
use std::time::Duration;

use super::theme::{MONO, R_LG, R_MD, R_SM, Tokens, Tone, tint, tokens};

// --- motion --------------------------------------------------------------------------------

pub mod motion {
    use gpui::SpringConfig;
    /// The nav's active tile, toggles, segmented controls (Electron: stiffness 500, damping 38).
    pub const SNAPPY: SpringConfig = SpringConfig::new(500.0, 38.0, 1.0);
    /// The sidebar's width (stiffness 420, damping 40).
    pub const RAIL: SpringConfig = SpringConfig::new(420.0, 40.0, 1.0);
    /// Values that roll (counts, bars).
    pub const SMOOTH: SpringConfig = SpringConfig::new(170.0, 26.0, 1.0);
}

/// Reduce Motion (the core's `reduceMotion` pref): springs settle at once, loops stop.
pub struct ReduceMotion(pub bool);
impl Global for ReduceMotion {}

pub fn reduced(cx: &App) -> bool {
    cx.try_global::<ReduceMotion>().map(|r| r.0).unwrap_or(false)
}

pub fn spring<T: SpringTarget>(cfg: SpringConfig, target: T, cx: &App) -> SpringAnimation<T> {
    let s = SpringAnimation::new(cfg).to(target);
    if reduced(cx) { s.with_epsilon(1e9) } else { s }
}

/// A short enter fade, the Electron app's page and screen transition (0.12s, ease-out).
pub fn fade_in<E: IntoElement + Styled + 'static>(id: impl Into<ElementId>, el: E, cx: &App) -> AnyElement {
    if reduced(cx) {
        return el.into_any_element();
    }
    el.with_animation(id, Animation::new(Duration::from_millis(130)).with_easing(ease_out_quint()), |e, t| e.opacity(t)).into_any_element()
}

// --- icons ---------------------------------------------------------------------------------

/// A Solar icon by the app's name for it (assets/icons/<name>.svg).
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

/// The same icon for gpui-component's controls (buttons, menu items).
pub fn ic(name: &str) -> Icon {
    Icon::default().path(SharedString::from(format!("icons/{name}.svg")))
}

/// The TUI's braille spinner (toolfeed.go), one frame per 100ms; still under Reduce Motion.
pub fn spinner(id: impl Into<ElementId>, color: Hsla, cx: &App) -> AnyElement {
    const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let base = div().flex_none().w(px(8.)).font_family(MONO).text_color(color).line_height(relative(1.0));
    if reduced(cx) {
        return base.child(FRAMES[0]).into_any_element();
    }
    base.with_animation(id, Animation::new(Duration::from_millis(1000)).repeat(), |d, t| {
        let i = ((t * 10.0) as usize).min(9);
        d.child(FRAMES[i])
    })
    .into_any_element()
}

pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |w, cx| Tooltip::new(text.clone()).build(w, cx)
}

// --- brand ---------------------------------------------------------------------------------

/// The TUI's wordmark: "niti" with the dot in the accent, monospace, an underline bar.
pub fn wordmark(size: f32, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .font_family(MONO)
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(size))
        .text_color(t.foreground)
        .child(div().flex().child("niti").child(div().text_color(t.primary).child(".")))
        .child(div().w(relative(0.62)).h(px((size / 7.0).max(2.0))).mt(px(size / 8.0)).rounded_full().bg(t.primary))
}

// --- avatars -------------------------------------------------------------------------------

const BLINK_PERIOD: f32 = 5200.0;
const BLINK_LENGTH: f32 = 160.0;

fn avatar_index(slot: usize) -> usize {
    slot % 6
}

/// An agent's identity mark: its character, on nothing. It blinks every few seconds (staggered by
/// slot) and bobs while working; the lead wears a ★; a status dot sits on the corner.
pub fn avatar(slot: usize, size: f32, working: bool, lead: bool, status: Option<crate::state::reducer::AgentStatus>, cx: &App) -> Div {
    use crate::state::reducer::AgentStatus;
    let t = tokens(cx);
    let i = avatar_index(slot);
    let open = SharedString::from(format!("avatars/niti{}.png", i + 1));
    let still = reduced(cx);
    let mut face = div().relative().size(px(size)).child(img(open).absolute().top_0().left_0().size(px(size)));
    if i != 3 && !still {
        let offset = (i as f32 * 1700.0) % BLINK_PERIOD;
        let blink = SharedString::from(format!("avatars/niti{}-blink.png", i + 1));
        face = face.child(
            img(blink).absolute().top_0().left_0().size(px(size)).with_animation(
                SharedString::from(format!("blink-{slot}-{size}")),
                Animation::new(Duration::from_millis(BLINK_PERIOD as u64)).repeat(),
                move |e, p| {
                    let ms = (p * BLINK_PERIOD + offset) % BLINK_PERIOD;
                    e.opacity(if ms < BLINK_LENGTH { 1.0 } else { 0.0 })
                },
            ),
        );
    }
    let face: AnyElement = if working && !still {
        face.with_animation(SharedString::from(format!("bob-{slot}-{size}")), Animation::new(Duration::from_millis(1100)).repeat().with_easing(ease_in_out), |d, p| {
            d.mt(px(-(1.0 - (p * 2.0 - 1.0).abs()) * 1.5))
        })
        .into_any_element()
    } else {
        face.into_any_element()
    };
    let dot = status.filter(|s| *s != AgentStatus::Idle).map(|s| match s {
        AgentStatus::Working => t.info,
        AgentStatus::Failed => t.destructive,
        _ => t.success,
    });
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(face)
        .when(lead, |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(-4.))
                    .right(px(-4.))
                    .size(px(14.))
                    .rounded_full()
                    .bg(t.background)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(9.))
                    .line_height(relative(1.0))
                    .text_color(t.warning)
                    .child("★"),
            )
        })
        .when_some(dot, |d, c| {
            d.child(div().absolute().bottom(px(-2.)).right(px(-2.)).size(px(10.)).rounded_full().bg(c).border_2().border_color(t.background))
        })
}

// --- text and small marks ------------------------------------------------------------------

pub fn kbd(s: impl Into<SharedString>, t: &Tokens) -> Div {
    div()
        .flex_none()
        .h(px(18.))
        .min_w(px(18.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(t.muted)
        .text_size(px(10.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.muted_fg)
        .child(s.into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BadgeKind {
    /// Solid primary.
    Default,
    /// Muted fill.
    Secondary,
    /// A hairline.
    Outline,
    /// A tone's ink on its tint.
    Tone(Tone),
}

/// shadcn's Badge: rounded-md px-2 py-0.5 text-xs font-medium.
pub fn badge(text: impl Into<SharedString>, kind: BadgeKind, t: &Tokens) -> Div {
    let base = div().flex().flex_none().items_center().gap(px(4.)).h(px(20.)).px(px(7.)).rounded(px(6.)).border_1().text_size(px(11.)).font_weight(FontWeight::MEDIUM).whitespace_nowrap();
    let base = match kind {
        BadgeKind::Default => base.bg(t.primary).border_color(transparent_black()).text_color(t.primary_fg),
        BadgeKind::Secondary => base.bg(t.secondary).border_color(transparent_black()).text_color(t.foreground),
        BadgeKind::Outline => base.border_color(t.border).text_color(t.foreground),
        BadgeKind::Tone(tn) => {
            let c = t.tone(tn);
            base.bg(tint(c, 12.)).border_color(tint(c, 25.)).text_color(c)
        }
    };
    base.child(text.into())
}

pub fn badge_icon(text: impl Into<SharedString>, icon_name: &str, tone: Tone, t: &Tokens) -> Div {
    let c = t.tone(tone);
    badge("", BadgeKind::Tone(tone), t).child(icon(icon_name, 11., c)).child(text.into())
}

pub fn separator(t: &Tokens) -> Div {
    div().h(px(1.)).w_full().flex_none().bg(t.border)
}

pub fn vseparator(t: &Tokens) -> Div {
    div().w(px(1.)).h_full().flex_none().bg(t.border)
}

/// A count that rolls to its new value instead of jumping.
pub fn rolling(id: impl Into<ElementId>, value: f64, format: fn(f64) -> String, cx: &App) -> AnyElement {
    if reduced(cx) {
        return div().child(format(value)).into_any_element();
    }
    div().with_spring(id, spring(motion::SMOOTH, value as f32, cx), move |d, v| d.child(format(v as f64))).into_any_element()
}

// --- surfaces and the page layout ----------------------------------------------------------

/// shadcn's Card: rounded-xl, a border, the card fill.
pub fn card(t: &Tokens) -> Div {
    div().bg(t.card).rounded(px(R_LG + 2.)).border_1().border_color(t.border)
}

/// Every page: a scroll area, the column centred between 24px gutters, sections 16px apart.
pub fn page(id: impl Into<ElementId>, wide: bool) -> (Stateful<Div>, Div) {
    let outer = div().id(id).size_full().overflow_y_scroll();
    let inner = div().relative().mx_auto().w_full().max_w(px(if wide { 1280. } else { 1152. })).flex().flex_col().gap(px(16.)).px(px(24.)).py(px(24.));
    (outer, inner)
}

/// A page's title row: 56px, the icon in a tinted square, title and one line under it, actions.
pub fn page_header(title: impl Into<SharedString>, description: Option<SharedString>, icon_name: Option<&str>, actions: Option<AnyElement>, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(16.))
        .h(px(56.))
        .when_some(icon_name, |d, n| {
            d.child(div().flex_none().size(px(36.)).rounded(px(R_LG)).bg(tint(t.primary, 12.)).border_1().border_color(tint(t.primary, 20.)).flex().items_center().justify_center().child(icon(n, 18., t.primary)))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(div().truncate().text_size(px(20.)).line_height(px(28.)).font_weight(FontWeight::SEMIBOLD).child(title.into()))
                .when_some(description, |d, s| d.child(div().truncate().text_size(px(13.)).line_height(px(20.)).text_color(t.muted_fg).child(s))),
        )
        .when_some(actions, |d, a| d.child(div().flex_none().flex().items_center().gap(px(8.)).child(a)))
}

/// A stat tile: fixed height, so a row of tiles is a row of equal boxes.
pub fn stat_tile(icon_name: &str, label: impl Into<SharedString>, value: AnyElement, sub: Option<SharedString>, tone: Option<Hsla>, t: &Tokens) -> Div {
    let sub = div().truncate().text_size(px(11.)).line_height(px(16.)).text_color(t.muted_fg).child(sub.unwrap_or_else(|| " ".into())).into_any_element();
    stat_tile_with(icon_name, label, value, sub, tone, t)
}

/// A stat tile whose last line is any element (a progress bar, say), in the same 16px slot.
pub fn stat_tile_with(icon_name: &str, label: impl Into<SharedString>, value: AnyElement, sub: AnyElement, tone: Option<Hsla>, t: &Tokens) -> Div {
    card(t)
        .relative()
        .h(px(104.))
        .min_w_0()
        .flex_1()
        .flex()
        .flex_col()
        .justify_between()
        .px(px(16.))
        .py(px(14.))
        .overflow_hidden()
        .child(div().flex().items_center().gap(px(6.)).h(px(16.)).text_size(px(12.)).text_color(t.muted_fg).child(icon(icon_name, 14., tone.unwrap_or(t.muted_fg))).child(div().truncate().child(label.into())))
        .child(div().truncate().text_size(px(24.)).line_height(px(32.)).font_weight(FontWeight::SEMIBOLD).child(value))
        .child(div().h(px(16.)).flex().flex_col().justify_center().child(sub))
}

/// A section: a card with a 64px header (icon, title, a line under it, an action) and a body.
pub fn section(title: impl Into<SharedString>, description: Option<SharedString>, icon_name: Option<&str>, action: Option<AnyElement>, body: impl IntoElement, flush: bool, t: &Tokens) -> Div {
    card(t)
        .min_w_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .min_h(px(64.))
                .px(px(20.))
                .py(px(12.))
                .border_b_1()
                .border_color(t.border)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .when_some(icon_name, |d, n| d.child(icon(n, 16., t.muted_fg)))
                                .child(div().truncate().child(title.into())),
                        )
                        .when_some(description, |d, s| d.child(div().mt(px(2.)).truncate().text_size(px(12.)).text_color(t.muted_fg).child(s))),
                )
                .when_some(action, |d, a| d.child(div().flex_none().child(a))),
        )
        .child(div().flex_1().min_h_0().when(!flush, |d| d.p(px(20.))).child(body))
}

/// Every empty area: a quiet, centred message.
pub fn empty_state(icon_name: &str, title: impl Into<SharedString>, description: Option<SharedString>, compact: bool, t: &Tokens) -> Div {
    let box_ = if compact { 32. } else { 40. };
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .text_center()
        .gap(px(if compact { 8. } else { 12. }))
        .p(px(if compact { 20. } else { 32. }))
        .child(div().size(px(box_)).rounded(px(R_LG)).bg(t.muted).flex().items_center().justify_center().child(icon(icon_name, if compact { 16. } else { 20. }, t.foreground)))
        .child(div().text_size(px(if compact { 13. } else { 14. })).font_weight(FontWeight::MEDIUM).child(title.into()))
        .when_some(description, |d, s| d.child(div().max_w(px(360.)).text_size(px(if compact { 12. } else { 13. })).text_color(t.muted_fg).child(s)))
}

/// A thin bar with a spring-driven fill.
pub fn bar(id: impl Into<ElementId>, pct: f32, height: f32, color: Hsla, cx: &App) -> Div {
    let t = tokens(cx);
    div().relative().w_full().h(px(height)).rounded_full().bg(t.muted).overflow_hidden().child(
        div().absolute().top_0().left_0().h_full().rounded_full().bg(color).with_spring(id, spring(motion::SMOOTH, pct.clamp(0.0, 100.0), cx), |d, v| d.w(relative(v.max(0.0) / 100.0))),
    )
}

/// A row that highlights on hover: list items, menu-like rows.
pub fn row(id: impl Into<ElementId>, t: &Tokens) -> Stateful<Div> {
    let hover = t.accent;
    div().id(id).flex().items_center().gap(px(8.)).rounded(px(R_SM)).cursor_pointer().hover(move |s| s.bg(hover))
}

/// A segmented control: options on a muted track, the chosen one raised; the tile springs.
pub fn segmented<F>(id: &str, options: &[(&str, Option<&str>)], selected: usize, width: f32, on_pick: F, cx: &App) -> Stateful<Div>
where
    F: Fn(usize, &mut Window, &mut App) + Clone + 'static,
{
    let t = tokens(cx).clone();
    let n = options.len().max(1) as f32;
    // A width of 0 sizes each segment to its label; otherwise they share the width equally.
    let widths: Vec<f32> = if width > 0. {
        vec![(width - 6.) / n; options.len()]
    } else {
        options.iter().map(|(text, ic)| text.chars().count() as f32 * 6.9 + if ic.is_some() { 18. } else { 0. } + 26.).collect()
    };
    let width = if width > 0. { width } else { widths.iter().sum::<f32>() + 6. };
    let left: f32 = 3. + widths.iter().take(selected).sum::<f32>();
    let seg = widths.get(selected).copied().unwrap_or(0.);
    let mut track = div().id(SharedString::from(format!("{id}-track"))).relative().flex().flex_none().w(px(width)).h(px(30.)).p(px(3.)).rounded(px(R_MD)).bg(t.muted).child(
        div()
            .absolute()
            .top(px(3.))
            .h(px(24.))
            .with_spring(SharedString::from(format!("{id}-tile")), spring(motion::SNAPPY, px(left), cx), |d, x| d.left(x))
            .child(
                div()
                    .h_full()
                    .rounded(px(R_SM - 1.))
                    .bg(t.background)
                    .border_1()
                    .border_color(t.border)
                    .with_spring(SharedString::from(format!("{id}-tile-w")), spring(motion::SNAPPY, px(seg), cx), |d, w| d.w(w)),
            ),
    );
    for (i, (text, ic_name)) in options.iter().enumerate() {
        let on = i == selected;
        let f = on_pick.clone();
        let color = if on { t.foreground } else { t.muted_fg };
        track = track.child(
            div()
                .id(SharedString::from(format!("{id}-{i}")))
                .relative()
                .flex()
                .flex_none()
                .w(px(widths[i]))
                .items_center()
                .justify_center()
                .gap(px(5.))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .cursor_pointer()
                .when_some(*ic_name, |d, n| d.child(icon(n, 13., color)))
                .child(text.to_string())
                .on_click(move |_, w, cx| f(i, w, cx)),
        );
    }
    track
}

/// Muted text helpers.
pub fn muted(s: impl Into<SharedString>, size: f32, t: &Tokens) -> Div {
    div().text_size(px(size)).text_color(t.muted_fg).child(s.into())
}

pub fn mono(s: impl Into<SharedString>, size: f32, color: Hsla) -> Div {
    div().font_family(MONO).text_size(px(size)).text_color(color).child(s.into())
}

pub fn eyebrow(s: impl Into<SharedString>, t: &Tokens) -> Div {
    div().text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(t.muted_fg.opacity(0.75)).child(s.into().to_uppercase())
}

#[allow(dead_code)]
pub const RADII: (f32, f32) = (R_SM, R_MD);
