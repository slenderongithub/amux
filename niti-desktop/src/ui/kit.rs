//! niti's own components, on top of gpui-component's shadcn set: Solar icons, the TUI's braille
//! spinner, the agents' avatars (they blink, glance and bob), the wordmark, and the layout system every
//! page is built from: page gutter 28 · section gap 16 · card padding 20 · radius 20.
//!
//! The revamp's vocabulary (the owner's references): soft raised cards, mono uppercase micro-labels,
//! pastel chips, footer pills with a dot, big numbers with small units, dark tooltip pills, and all
//! colour spent on data (stacked bars, the dot grid). Motion: things arrive — bars grow from the
//! baseline in a stagger, numbers roll, rows reveal one after another.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use gpui_component::Icon;
use gpui_component::tooltip::Tooltip;
use std::time::Duration;

use super::theme::{MONO, R_LG, R_MD, R_SM, R_XL, Tokens, Tone, tint, tokens};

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

/// A tooltip: a dark pill, the label and (after two spaces in the text) its shortcut in a muted
/// tone — "Toggle sidebar  ⌘B".
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text: SharedString = text.into();
    move |w, cx| {
        let t = tokens(cx).clone();
        let (label, key) = match text.split_once("  ") {
            Some((a, b)) => (a.to_string(), Some(b.trim().to_string())),
            None => (text.to_string(), None),
        };
        let (bg, fg) = (t.tip, t.tip_fg);
        Tooltip::element(move |_, _| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .max_w(px(320.))
                .text_size(px(12.))
                .text_color(fg)
                .child(div().child(label.clone()))
                .when_some(key.clone(), |d, k| d.child(div().flex_none().font_family(MONO).text_size(px(10.5)).text_color(fg.opacity(0.55)).child(k)))
        })
        .bg(bg)
        .border_color(bg)
        .rounded(px(8.))
        .py(px(5.))
        .px(px(9.))
        .build(w, cx)
    }
}

// --- brand ---------------------------------------------------------------------------------

/// niti's logo, drawn sharp at any size: the rounded ink tile, and the web (a one-colour SVG,
/// clipped to the tile's corner radius in the file) tinted on it.
pub fn logo(size: f32, t: &Tokens) -> Div {
    div().flex_none().size(px(size)).rounded(px(size * 228. / 1024.)).bg(t.logo_tile).child(svg().path("brand/web.svg").size_full().text_color(t.logo_web))
}

/// The wordmark: niti's logo (the web in the corner, assets/brand) beside the name.
pub fn wordmark(size: f32, t: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(size * 0.4))
        .child(logo(size * 1.3, t))
        .child(div().text_size(px(size)).font_weight(FontWeight::SEMIBOLD).text_color(t.foreground).child("niti"))
}

// --- avatars -------------------------------------------------------------------------------

/// One loop of an agent's face: a blink, a glance left, a glance right, another blink.
const FACE_PERIOD: f32 = 8000.0;

fn avatar_index(slot: usize) -> usize {
    slot % 6
}

/// Where each character's eyes sit, in its 256-unit drawing (scripts make the PNGs): the centre
/// line's height. Eyes are 22×40 pills, centred 28 units either side of the middle.
const EYE_Y: [f32; 6] = [124., 124., 160., 128., 128., 138.];

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The eyes at `ms` into the loop: how far they look sideways (-1 left, 1 right) and how open
/// they are (1 open, ~0.2 shut).
fn gaze(ms: f32) -> (f32, f32) {
    let glance = |from: f32, to: f32| smooth(from, from + 220., ms) * (1.0 - smooth(to - 220., to, ms));
    let dx = -glance(2200., 3400.) + glance(5000., 6200.);
    let blink = |at: f32| 1.0 - (1.0 - ((ms - at) / 90.).abs()).max(0.0);
    let open = blink(90.).min(blink(6690.)).max(0.0);
    (dx, 0.2 + 0.8 * open)
}

/// An agent's identity mark: its character, on nothing. Its eyes blink and glance left and right
/// every few seconds (staggered by slot), and it bobs while working; the lead wears a ★; a status
/// dot sits on the corner. Under Reduce Motion the eyes hold still.
pub fn avatar(slot: usize, size: f32, working: bool, lead: bool, status: Option<crate::state::reducer::AgentStatus>, cx: &App) -> Div {
    use crate::state::reducer::AgentStatus;
    let t = tokens(cx);
    let i = avatar_index(slot);
    let still = reduced(cx);
    // The body is one colour, so it's an SVG GPUI draws sharp at any size; the eyes go on top.
    let body = SharedString::from(format!("avatars/niti{}.svg", i + 1));
    let k = size / 256.;
    let (ew, eh, ey) = (22. * k, 40. * k, EYE_Y[i] * k);
    let offset = (slot as f32 * 2300.0) % FACE_PERIOD;
    let mut face = div().relative().size(px(size)).child(svg().path(body).absolute().top_0().left_0().size(px(size)).text_color(t.faces[i]));
    for (n, cx_units) in [100.0f32, 156.0].into_iter().enumerate() {
        let x = cx_units * k;
        let eye = div().absolute().w(px(ew)).rounded_full().bg(t.eye);
        let place = move |e: Div, dx: f32, open: f32| {
            let h = eh * open;
            e.left(px(x - ew / 2. + dx * 11. * k)).top(px(ey - h / 2.)).h(px(h))
        };
        face = face.child(if still {
            place(eye, 0., 1.).into_any_element()
        } else {
            eye.with_animation(SharedString::from(format!("eye-{slot}-{size}-{n}")), Animation::new(Duration::from_millis(FACE_PERIOD as u64)).repeat(), move |e, p| {
                let (dx, open) = gaze((p * FACE_PERIOD + offset) % FACE_PERIOD);
                place(e, dx, open)
            })
            .into_any_element()
        });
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
            // Scaled with the face, ringed in the page colour so it reads over any body shape.
            let ds = (size * 0.2).max(10.);
            d.child(div().absolute().bottom(px(-ds * 0.15)).right(px(-ds * 0.15)).size(px(ds)).rounded_full().bg(c).border(px((ds * 0.2).max(2.))).border_color(t.background))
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
        .rounded(px(5.))
        .bg(t.card)
        .border_1()
        .border_color(t.border)
        .font_family(MONO)
        .text_size(px(10.))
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
    let base = div().flex().flex_none().items_center().gap(px(4.)).h(px(20.)).px(px(7.)).rounded(px(6.)).border_1().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).whitespace_nowrap();
    let base = match kind {
        BadgeKind::Default => base.bg(t.primary).border_color(transparent_black()).text_color(t.primary_fg),
        BadgeKind::Secondary => base.bg(t.secondary).border_color(transparent_black()).text_color(t.foreground),
        // Labels are solid (the owner): "outline" is the neutral tint.
        BadgeKind::Outline => base.bg(t.muted).border_color(transparent_black()).text_color(t.foreground),
        BadgeKind::Tone(tn) => {
            let c = t.tone(tn);
            base.bg(tint(c, 12.)).border_color(transparent_black()).text_color(c)
        }
    };
    base.child(text.into())
}

/// A status label (as `dot_chip`; kept for its callers).
pub fn status_pill(text: impl Into<SharedString>, _icon_name: &str, tone: Tone, t: &Tokens) -> Div {
    let c = t.tone(tone);
    div().flex().flex_none().items_center().gap(px(5.)).h(px(22.)).px(px(8.)).rounded(px(6.)).bg(tint(c, if t.dark { 14. } else { 11. })).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(c).whitespace_nowrap().child(text.into())
}

/// A tag chip: mono uppercase on a pastel tint (ALERT, DIAGNOSE, RESOLVED).
pub fn chip(text: impl Into<SharedString>, color: Hsla, t: &Tokens) -> Div {
    let s: SharedString = text.into();
    div().flex().flex_none().items_center().h(px(18.)).px(px(6.)).rounded(px(5.)).bg(tint(color, if t.dark { 16. } else { 10. })).font_family(MONO).text_size(px(9.5)).font_weight(FontWeight::MEDIUM).text_color(color).whitespace_nowrap().child(s.to_uppercase())
}

/// A footer pill: a dot, a muted label, a value ("● Agents resolve 69%").
pub fn pill(dot: Option<Hsla>, label: impl Into<SharedString>, value: impl Into<SharedString>, t: &Tokens) -> Div {
    let v: SharedString = value.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(26.))
        .px(px(10.))
        .rounded_full()
        .bg(t.card)
        .border_1()
        .border_color(t.border)
        .text_size(px(11.5))
        .whitespace_nowrap()
        .when_some(dot, |d, c| d.child(div().size(px(6.)).rounded_full().bg(c)))
        .child(div().text_color(t.muted_fg).child(label.into()))
        .when(!v.is_empty(), |d| d.child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.foreground).child(v)))
}

/// A legend entry: a small rounded square, a label, an optional value.
pub fn legend(color: Hsla, label: impl Into<SharedString>, value: Option<SharedString>, t: &Tokens) -> Div {
    div().flex().flex_none().items_center().gap(px(6.)).text_size(px(12.)).text_color(t.muted_fg).child(div().flex_none().size(px(9.)).rounded(px(2.5)).bg(color)).child(label.into()).when_some(value, |d, v| d.child(div().ml_auto().pl(px(12.)).font_family(MONO).text_size(px(11.5)).text_color(t.foreground).child(v)))
}

/// A number with a small unit beside it ("58.2k tokens", "420 ms").
pub fn figure(value: impl IntoElement, unit: Option<&str>, size: f32, t: &Tokens) -> Div {
    div().flex().items_baseline().gap(px(4.)).child(div().text_size(px(size)).line_height(relative(1.15)).font_weight(FontWeight::SEMIBOLD).child(value)).when_some(unit.map(|u| u.to_string()), |d, u| d.child(div().text_size(px((size * 0.5).max(11.))).text_color(t.muted_fg).child(u)))
}

/// A stacked bar: segments side by side with hairline gaps, each springing to its share.
pub fn stack_bar(id: &str, segments: &[(f64, Hsla)], height: f32, cx: &App) -> Div {
    let t = tokens(cx);
    let total: f64 = segments.iter().map(|(v, _)| v.max(0.0)).sum();
    let mut row = div().flex().w_full().h(px(height)).gap(px(3.));
    if total <= 0.0 {
        return row.child(div().flex_1().h_full().rounded_full().bg(t.muted));
    }
    for (i, (v, c)) in segments.iter().enumerate() {
        if *v <= 0.0 {
            continue;
        }
        let share = (*v / total) as f32;
        row = row.child(div().h_full().rounded_full().bg(*c).with_spring(SharedString::from(format!("{id}-{i}")), spring(motion::SMOOTH, share, cx).from(0.0), |d, w| d.flex_basis(px(0.)).min_w(px(2.)).flex_grow(w.max(0.0001))));
    }
    row
}

/// The context window as a grid of dots: `cells` coloured runs in order, the rest empty.
pub fn dot_grid(runs: &[(usize, Hsla)], total: usize, cols: usize, cell: f32, t: &Tokens) -> Div {
    let gap = (cell * 0.28).max(2.);
    let mut colours: Vec<Hsla> = Vec::with_capacity(total);
    for (n, c) in runs {
        colours.extend(std::iter::repeat_n(*c, *n));
    }
    colours.truncate(total);
    let empty = t.foreground.opacity(if t.dark { 0.06 } else { 0.05 });
    let mut grid = div().flex().flex_col().gap(px(gap));
    for r in 0..total.div_ceil(cols.max(1)) {
        let mut line = div().flex().gap(px(gap));
        for c in 0..cols {
            let i = r * cols + c;
            if i >= total {
                break;
            }
            line = line.child(div().size(px(cell)).rounded(px(cell * 0.28)).bg(colours.get(i).copied().unwrap_or(empty)));
        }
        grid = grid.child(line);
    }
    grid
}

/// Arrival: fades in and rises 6px, `index` steps of 45ms after its siblings (the references'
/// staggered reveal). Settles at once under Reduce Motion.
pub fn rise<E: IntoElement + Styled + 'static>(id: impl Into<ElementId>, index: usize, el: E, cx: &App) -> AnyElement {
    if reduced(cx) {
        return el.into_any_element();
    }
    let delay = (index.min(12) as f32) * 45.0;
    let dur = 320.0;
    let total = delay + dur;
    let ease = ease_out_quint();
    el.with_animation(id, Animation::new(Duration::from_millis(total as u64)), move |e, p| {
        let local = ((p * total - delay) / dur).clamp(0.0, 1.0);
        let k = ease(local);
        e.opacity(k).mt(px((1.0 - k) * 6.0))
    })
    .into_any_element()
}

/// A bar's height grows from the baseline on arrival (a stagger by `index`).
pub fn grow(id: impl Into<ElementId>, index: usize, frac: f32, el: Div, cx: &App) -> AnyElement {
    if reduced(cx) {
        return el.h(relative(frac)).into_any_element();
    }
    let delay = (index.min(30) as f32) * 22.0;
    let dur = 520.0;
    let total = delay + dur;
    let ease = ease_out_quint();
    el.with_animation(id, Animation::new(Duration::from_millis(total as u64)), move |e, p| {
        let local = ((p * total - delay) / dur).clamp(0.0, 1.0);
        e.h(relative(frac * ease(local)))
    })
    .into_any_element()
}

/// The soft shadow a raised surface casts (light only; dark surfaces use their border).
/// A pane: a rounded, raised panel. Panes sit apart with a gap, never split by a hairline.
pub fn pane(t: &Tokens) -> Div {
    div().relative().overflow_hidden().rounded(px(R_LG + 2.)).border_1().border_color(t.sidebar_border).bg(t.panel).shadow(soft_shadow(t))
}

/// The divider between two resizable panes: nothing visible at rest (the gap shows the split), a pill
/// while the pointer is on it.
pub fn pane_handle() -> gpui_base::ResizeHandleRenderer {
    std::rc::Rc::new(|h: &gpui_base::ResizeHandleContext, _: &mut Window, cx: &mut App| {
        // Declining to draw would bring back base's hairline, so idle draws an empty line.
        let len = match h.state() {
            gpui_base::ResizeHandleState::Idle => return Some(div().flex_none().w(px(1.)).h_full().into_any_element()),
            gpui_base::ResizeHandleState::Hovered => 24.,
            gpui_base::ResizeHandleState::Pressed => 32.,
            gpui_base::ResizeHandleState::Dragging => 44.,
        };
        let c = tokens(cx).muted_fg;
        Some(div().flex_none().w(px(1.)).h_full().flex().items_center().child(div().flex_none().ml(px(-1.)).w(px(3.)).h(px(len)).rounded_full().bg(c).opacity(0.6)).into_any_element())
    })
}

pub fn soft_shadow(t: &Tokens) -> Vec<BoxShadow> {
    if t.dark {
        vec![]
    } else {
        vec![BoxShadow::new(px(0.), px(1.), t.shadow).blur_radius(px(2.)), BoxShadow::new(px(0.), px(6.), t.shadow.opacity(0.7)).blur_radius(px(18.)).spread_radius(px(-6.))]
    }
}

/// Labels carry no icons (the owner): this is a tone badge; the icon name is ignored.
pub fn badge_icon(text: impl Into<SharedString>, _icon_name: &str, tone: Tone, t: &Tokens) -> Div {
    badge(text, BadgeKind::Tone(tone), t)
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

/// A card: large radius, hairline border, the card fill, a soft shadow on light.
pub fn card(t: &Tokens) -> Div {
    div().bg(t.card).rounded(px(R_XL)).border_1().border_color(t.border).shadow(soft_shadow(t))
}

/// A card nested inside a card: smaller radius, the muted fill, no shadow.
pub fn inset(t: &Tokens) -> Div {
    div().bg(t.muted.opacity(if t.dark { 0.6 } else { 0.7 })).rounded(px(R_LG)).border_1().border_color(t.border.opacity(0.6))
}

/// Every page: a scroll area, the column centred between 24px gutters, sections 16px apart.
pub fn page(id: impl Into<ElementId>, wide: bool) -> (Stateful<Div>, Div) {
    let outer = div().id(id).size_full().overflow_y_scroll();
    let inner = div().relative().mx_auto().w_full().max_w(px(if wide { 1280. } else { 1152. })).flex().flex_col().gap(px(14.)).px(px(24.)).pt(px(20.)).pb(px(28.));
    (outer, inner)
}

/// A page's title row: a large title, then a meta line (icon · text), actions on the right.
pub fn page_header(title: impl Into<SharedString>, _description: Option<SharedString>, _icon_name: Option<&str>, actions: Option<AnyElement>, t: &Tokens) -> Div {
    page_header_with(title, None, vec![], actions, t)
}

/// The full title row: title, a status pill beside it, a meta row of (icon, text) pairs under it.
pub fn page_header_with(title: impl Into<SharedString>, status: Option<AnyElement>, meta: Vec<(String, SharedString)>, actions: Option<AnyElement>, t: &Tokens) -> Div {
    let mut meta_row = div().flex().flex_wrap().items_center().gap_x(px(16.)).gap_y(px(4.)).text_size(px(12.5)).text_color(t.muted_fg);
    let has_meta = !meta.is_empty();
    for (ic_name, text) in meta {
        meta_row = meta_row.child(div().flex().items_center().gap(px(5.)).min_w_0().child(icon(&ic_name, 13., t.muted_fg)).child(div().truncate().child(text)));
    }
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap(px(16.))
        .pb(px(4.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .child(div().flex().items_center().gap(px(10.)).min_w_0().child(div().truncate().text_size(px(23.)).line_height(px(30.)).font_weight(FontWeight::MEDIUM).child(title.into())).children(status))
                .when(has_meta, |d| d.child(meta_row)),
        )
        .when_some(actions, |d, a| d.child(div().flex_none().pt(px(2.)).flex().items_center().gap(px(8.)).child(a)))
}

/// A stat tile: fixed height, so a row of tiles is a row of equal boxes.
pub fn stat_tile(icon_name: &str, label: impl Into<SharedString>, value: AnyElement, sub: Option<SharedString>, tone: Option<Hsla>, t: &Tokens) -> Div {
    let sub = div().truncate().text_size(px(11.)).line_height(px(16.)).text_color(t.muted_fg).child(sub.unwrap_or_else(|| " ".into())).into_any_element();
    stat_tile_with(icon_name, label, value, sub, tone, t)
}

/// A stat tile whose last line is any element (a progress bar, say), in the same 16px slot.
pub fn stat_tile_with(_icon_name: &str, label: impl Into<SharedString>, value: AnyElement, sub: AnyElement, _tone: Option<Hsla>, t: &Tokens) -> Div {
    card(t)
        .relative()
        .h(px(98.))
        .min_w_0()
        .flex_1()
        .flex()
        .flex_col()
        .justify_between()
        .px(px(16.))
        .py(px(14.))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .h(px(16.))
                .text_size(px(12.5))
                .text_color(t.muted_fg)
                .child(div().flex_1().min_w_0().truncate().child(label.into())),
        )
        .child(div().truncate().text_size(px(24.)).line_height(px(30.)).font_weight(FontWeight::MEDIUM).child(value))
        .child(div().h(px(16.)).flex().flex_col().justify_center().text_size(px(12.)).child(sub))
}

/// A section: a card with a 64px header (icon, title, a line under it, an action) and a body.
pub fn section(title: impl Into<SharedString>, _description: Option<SharedString>, _icon_name: Option<&str>, action: Option<AnyElement>, body: impl IntoElement, flush: bool, t: &Tokens) -> Div {
    // Minimal (the owner): a title and an action, no icon and no line under it.
    let (description, icon_name): (Option<SharedString>, Option<&str>) = (None, None);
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
                .min_h(px(48.))
                .px(px(16.))
                .pt(px(12.))
                .pb(px(if flush { 12. } else { 4. }))
                .when(flush, |d| d.border_b_1().border_color(t.border))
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
                                .font_weight(FontWeight::MEDIUM)
                                .when_some(icon_name, |d, n| d.child(icon(n, 16., t.muted_fg)))
                                .child(div().truncate().child(title.into())),
                        )
                        .when_some(description, |d, s| d.child(div().mt(px(2.)).truncate().text_size(px(12.5)).text_color(t.muted_fg).child(s))),
                )
                .when_some(action, |d, a| d.child(div().flex_none().child(a))),
        )
        .child(div().flex_1().min_h_0().when(!flush, |d| d.px(px(16.)).pt(px(10.)).pb(px(16.))).child(body))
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
        .child(div().size(px(box_)).rounded_full().bg(t.muted).border_1().border_color(t.border).flex().items_center().justify_center().child(icon(icon_name, if compact { 16. } else { 20. }, t.muted_fg)))
        .child(div().text_size(px(if compact { 13. } else { 14. })).font_weight(FontWeight::MEDIUM).child(title.into()))
        .when_some(description, |d, s| d.child(div().max_w(px(360.)).text_size(px(if compact { 12. } else { 13. })).text_color(t.muted_fg).child(s)))
}

/// A thin bar with a spring-driven fill.
pub fn bar(id: impl Into<ElementId>, pct: f32, height: f32, color: Hsla, cx: &App) -> Div {
    let t = tokens(cx);
    div().relative().w_full().h(px(height)).rounded_full().bg(t.muted).overflow_hidden().child(
        div().absolute().top_0().left_0().h_full().rounded_full().bg(color).with_spring(id, spring(motion::SMOOTH, pct.clamp(0.0, 100.0), cx).from(0.0), |d, v| d.w(relative(v.max(0.0) / 100.0))),
    )
}

/// A row that highlights on hover: list items, menu-like rows.
pub fn row(id: impl Into<ElementId>, t: &Tokens) -> Stateful<Div> {
    let hover = t.accent;
    div().id(id).flex().items_center().gap(px(8.)).rounded(px(R_MD)).cursor_pointer().hover(move |s| s.bg(hover))
}

/// A segmented control: options on a muted track, the chosen one on niti's light blue; the tile
/// springs.
pub fn segmented<F>(id: &str, options: &[(&str, Option<&str>)], selected: usize, width: f32, on_pick: F, cx: &App) -> Stateful<Div>
where
    F: Fn(usize, &mut Window, &mut App) + Clone + 'static,
{
    segmented_with(id, options, &[], selected, width, on_pick, cx)
}

/// [`segmented`], where a segment may wear its own fill and ink when chosen (Plan is yellow).
pub fn segmented_with<F>(id: &str, options: &[(&str, Option<&str>)], fills: &[Option<(Hsla, Hsla)>], selected: usize, width: f32, on_pick: F, cx: &App) -> Stateful<Div>
where
    F: Fn(usize, &mut Window, &mut App) + Clone + 'static,
{
    let t = tokens(cx).clone();
    let (tile_bg, tile_fg) = fills.get(selected).copied().flatten().unwrap_or((t.brand, t.brand_fg));
    let n = options.len().max(1) as f32;
    // A width of 0 sizes each segment to its label; otherwise they share the width equally.
    let widths: Vec<f32> = if width > 0. {
        vec![(width - 6.) / n; options.len()]
    } else {
        options.iter().map(|(text, ic)| text.chars().count() as f32 * 7.2 + if ic.is_some() { 20. } else { 0. } + 28.).collect()
    };
    let width = if width > 0. { width } else { widths.iter().sum::<f32>() + 6. };
    let left: f32 = 3. + widths.iter().take(selected).sum::<f32>();
    let seg = widths.get(selected).copied().unwrap_or(0.);
    let mut track = div().id(SharedString::from(format!("{id}-track"))).relative().flex().flex_none().w(px(width)).h(px(33.)).p(px(3.)).rounded_full().bg(t.muted).child(
        div()
            .absolute()
            .top(px(3.))
            .h(px(27.))
            .with_spring(SharedString::from(format!("{id}-tile")), spring(motion::SNAPPY, px(left), cx), |d, x| d.left(x))
            .child(
                div()
                    .h_full()
                    .rounded_full()
                    .bg(tile_bg)
                    .with_spring(SharedString::from(format!("{id}-tile-w")), spring(motion::SNAPPY, px(seg), cx), |d, w| d.w(w)),
            ),
    );
    for (i, (text, ic_name)) in options.iter().enumerate() {
        let on = i == selected;
        let f = on_pick.clone();
        let color = if on { tile_fg } else { t.muted_fg };
        track = track.child(
            div()
                .id(SharedString::from(format!("{id}-{i}")))
                .relative()
                .flex()
                .flex_none()
                .w(px(widths[i]))
                .items_center()
                .justify_center()
                .gap(px(6.))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .cursor_pointer()
                .when_some(*ic_name, |d, n| d.child(icon(n, 14., color)))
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

/// A group label: small, muted, sentence case ("Configure", "Team").
pub fn eyebrow(s: impl Into<SharedString>, t: &Tokens) -> Div {
    div().text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child(s.into())
}

/// A micro-label for data: mono, uppercase, muted (RUN, TICKET #4471).
pub fn micro(s: impl Into<SharedString>, t: &Tokens) -> Div {
    div().font_family(MONO).text_size(px(10.)).font_weight(FontWeight::MEDIUM).text_color(t.muted_fg).child(s.into().to_uppercase())
}

/// A status label: a word on the tone's solid tint, nothing else ("Completed", "Waiting").
pub fn dot_chip(text: impl Into<SharedString>, color: Hsla, t: &Tokens) -> Div {
    div().flex().flex_none().items_center().gap(px(6.)).h(px(22.)).px(px(8.)).rounded(px(6.)).bg(tint(color, if t.dark { 14. } else { 11. })).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(color).whitespace_nowrap().child(text.into())
}

/// A delta chip: an arrow and a change on green or red ("↑ 14.8%").
pub fn delta(text: impl Into<SharedString>, up: bool, good: bool, t: &Tokens) -> Div {
    let c = if good { t.success } else { t.destructive };
    div().flex().flex_none().items_center().gap(px(3.)).h(px(20.)).px(px(6.)).rounded(px(5.)).bg(tint(c, 13.)).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(c).child(if up { "↑" } else { "↓" }).child(text.into())
}

/// A sparkline: a series as thin bars rising from the baseline (they grow in on arrival).
pub fn spark(id: &str, values: &[f64], color: Hsla, w: f32, h: f32, cx: &App) -> Div {
    let max = values.iter().cloned().fold(0.0f64, f64::max).max(1e-9);
    let n = values.len().max(1);
    let bw = ((w - (n as f32 - 1.0) * 2.0) / n as f32).max(1.5);
    let mut row = div().flex().items_end().gap(px(2.)).w(px(w)).h(px(h));
    for (i, v) in values.iter().enumerate() {
        let frac = ((v / max) as f32).clamp(0.06, 1.0);
        row = row.child(grow(SharedString::from(format!("{id}-{i}")), i, frac, div().w(px(bw)).rounded(px(1.5)).bg(color.opacity(if i + 1 == n { 1.0 } else { 0.55 })), cx));
    }
    row
}

#[allow(dead_code)]
pub const RADII: (f32, f32) = (R_SM, R_MD);

/// Markdown in niti's own type, not the markdown view's defaults: modest headings, a little more
/// air between paragraphs, code on the muted fill with large corners, tables that scroll sideways.
pub fn prose_style(t: &Tokens) -> gpui_component::text::TextViewStyle {
    use gpui_component::highlighter::HighlightTheme;
    let mut table = StyleRefinement::default().rounded(px(R_MD));
    table.overflow.x = Some(Overflow::Scroll);
    gpui_component::text::TextViewStyle {
        is_dark: t.dark,
        highlight_theme: if t.dark { HighlightTheme::default_dark() } else { HighlightTheme::default_light() },
        ..Default::default()
    }
    .paragraph_gap(rems(0.85))
    .heading_font_size(|level, _| px(match level {
        1 => 20.,
        2 => 16.,
        3 => 14.5,
        _ => 14.,
    }))
    .code_block(StyleRefinement::default().rounded(px(R_MD)).bg(t.muted).p(px(14.)))
    .inline_code(HighlightStyle { background_color: Some(t.muted), ..Default::default() })
    .table(table)
}

#[cfg(test)]
mod face_tests {
    use super::gaze;

    #[test]
    fn eyes_blink_and_glance_then_rest() {
        assert_eq!(gaze(1000.), (0.0, 1.0));
        assert!((gaze(90.).1 - 0.2).abs() < 1e-4, "shut mid-blink");
        assert!((gaze(2800.).0 + 1.0).abs() < 1e-4, "looking left");
        assert!((gaze(5600.).0 - 1.0).abs() < 1e-4, "looking right");
        assert_eq!(gaze(7500.), (0.0, 1.0));
    }
}
