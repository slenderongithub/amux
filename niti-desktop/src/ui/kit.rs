//! niti's components, drawn from the tokens in `theme`. Compound where it matters (a `card` has a
//! header and a body, CLAUDE.md UI rule 3); every control has a hover, a press and a focus ring;
//! everything spatial moves on a spring (`motion`), colour and opacity never overshoot.

use gpui::prelude::FluentBuilder as _;
use gpui::*;
use std::time::Duration;

use super::theme::{FONT, MONO, R_CARD, R_CTRL, R_SMALL, Tokens, Tone, tokens};

// --- motion --------------------------------------------------------------------------------

pub mod motion {
    use gpui::SpringConfig;
    /// Controls: quick, a touch of give.
    pub const SNAPPY: SpringConfig = SpringConfig::new(520.0, 38.0, 1.0);
    /// Things moving across the window: calmer, a soft settle.
    pub const SMOOTH: SpringConfig = SpringConfig::new(260.0, 30.0, 1.0);
    /// Something arriving (a card, a sheet): a little overshoot.
    pub const BOUNCY: SpringConfig = SpringConfig::new(340.0, 22.0, 1.0);
}

/// Reduce Motion: springs jump to their target, loops stop.
pub fn reduced(cx: &App) -> bool {
    cx.try_global::<ReduceMotion>().map(|r| r.0).unwrap_or(false)
}
pub struct ReduceMotion(pub bool);
impl Global for ReduceMotion {}

/// A spring that has already settled when motion is reduced.
pub fn spring<T: SpringTarget>(cfg: SpringConfig, target: T, cx: &App) -> SpringAnimation<T> {
    let s = SpringAnimation::new(cfg).to(target);
    if reduced(cx) { s.with_epsilon(1e9) } else { s }
}

// --- icons ---------------------------------------------------------------------------------

pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

/// A rotating loader.
pub fn spinner(id: impl Into<ElementId>, size: f32, color: Hsla, cx: &App) -> AnyElement {
    let base = icon("loader-circle", size, color);
    if reduced(cx) {
        return base.into_any_element();
    }
    base.with_animation(id, Animation::new(Duration::from_millis(900)).repeat(), |s, d| s.with_transformation(Transformation::rotate(percentage(d))))
        .into_any_element()
}

/// A small dot that breathes while something is live.
pub fn live_dot(id: impl Into<ElementId>, color: Hsla, cx: &App) -> AnyElement {
    let dot = div().size(px(7.)).rounded_full().bg(color).flex_none();
    if reduced(cx) {
        return dot.into_any_element();
    }
    dot.with_animation(id, Animation::new(Duration::from_millis(1400)).repeat().with_easing(ease_in_out), |d, t| {
        let a = 0.45 + 0.55 * (1.0 - (t * 2.0 - 1.0).abs());
        d.opacity(a)
    })
    .into_any_element()
}

// --- text ----------------------------------------------------------------------------------

pub fn label(s: impl Into<SharedString>, t: &Tokens) -> Div {
    div().text_size(px(13.)).text_color(t.ink_2).child(s.into())
}

pub fn caption(s: impl Into<SharedString>, t: &Tokens) -> Div {
    div().text_size(px(11.5)).text_color(t.ink_3).child(s.into())
}

pub fn eyebrow(s: impl Into<SharedString>, t: &Tokens) -> Div {
    div().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.ink_3).child(s.into().to_uppercase())
}

pub fn mono(s: impl Into<SharedString>, t: &Tokens) -> Div {
    div().font_family(MONO).text_size(px(12.)).text_color(t.ink_2).child(s.into())
}

pub fn title(s: impl Into<SharedString>, t: &Tokens) -> Div {
    div().text_size(px(22.)).font_weight(FontWeight::BOLD).text_color(t.ink).child(s.into())
}

/// A big, bold number, the references' dashboard numerals.
pub fn numeral(s: impl Into<SharedString>, size: f32, t: &Tokens) -> Div {
    div().text_size(px(size)).font_weight(FontWeight::BOLD).text_color(t.ink).line_height(relative(1.0)).child(s.into())
}

pub fn kbd(s: impl Into<SharedString>, t: &Tokens) -> Div {
    div()
        .px(px(5.))
        .h(px(18.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .bg(t.raised)
        .border_1()
        .border_color(t.line)
        .font_family(FONT)
        .text_size(px(10.5))
        .text_color(t.ink_3)
        .child(s.into())
}

// --- surfaces ------------------------------------------------------------------------------

/// A card on the ground: white (charcoal), very round, lifted by a soft neutral shadow.
pub fn card(t: &Tokens) -> Div {
    div().bg(t.card).rounded(px(R_CARD)).shadow(t.lift()).border_1().border_color(if t.dark { t.line } else { transparent_black() })
}

pub fn card_header(title_text: impl Into<SharedString>, t: &Tokens) -> Div {
    div().flex().items_center().justify_between().px(px(18.)).pt(px(16.)).pb(px(6.)).child(
        div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(t.ink).child(title_text.into()),
    )
}

pub fn card_body() -> Div {
    div().px(px(18.)).pb(px(16.)).pt(px(4.))
}

pub fn divider(t: &Tokens) -> Div {
    div().h(px(1.)).w_full().bg(t.line)
}

/// The grainy gradient as a fill behind `child`, clipped to `radius`.
pub fn gradient_fill(radius: f32) -> Img {
    img("textures/grad-wide.jpg").absolute().top_0().left_0().size_full().rounded(px(radius)).object_fit(ObjectFit::Cover)
}

/// A glossy, blurred highlight across the top of a gradient control.
pub fn gloss(radius: f32) -> Div {
    div().absolute().top_0().left_0().w_full().h_1_2().rounded_t(px(radius)).bg(linear_gradient(
        180.,
        linear_color_stop(hsla(0., 0., 1., 0.32), 0.),
        linear_color_stop(hsla(0., 0., 1., 0.0), 1.),
    ))
}

// --- chips ---------------------------------------------------------------------------------

/// A pastel status chip with a same-hue icon: "Pending", "In progress", "Done".
pub fn chip(text: impl Into<SharedString>, tone: Tone, icon_name: Option<&str>, t: &Tokens) -> Div {
    let (bg, ink) = t.tone(tone);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .h(px(22.))
        .px(px(8.))
        .rounded_full()
        .bg(bg)
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink)
        .whitespace_nowrap()
        .when_some(icon_name, |d, n| d.child(icon(n, 12., ink)))
        .child(text.into())
}

// --- buttons -------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    /// The one thing to do: the grainy gradient with a gloss.
    Primary,
    /// Solid ink on the ground.
    Solid,
    /// A quiet filled control.
    Secondary,
    /// Text only until hovered.
    Ghost,
    /// Destructive.
    Danger,
    /// A hairline outline.
    Outline,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Sm,
    Md,
    Lg,
}

type ClickFn = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<&'static str>,
    trailing: Option<AnyElement>,
    variant: Variant,
    size: Size,
    disabled: bool,
    full: bool,
    selected: bool,
    tooltip: Option<SharedString>,
    on_click: Option<ClickFn>,
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button {
        id: id.into(),
        label: Some(label.into()),
        icon: None,
        trailing: None,
        variant: Variant::Secondary,
        size: Size::Md,
        disabled: false,
        full: false,
        selected: false,
        tooltip: None,
        on_click: None,
    }
}

pub fn icon_button(id: impl Into<ElementId>, icon_name: &'static str) -> Button {
    Button { label: None, icon: Some(icon_name), variant: Variant::Ghost, ..button(id, "") }
}

impl Button {
    pub fn variant(mut self, v: Variant) -> Self {
        self.variant = v;
        self
    }
    pub fn primary(self) -> Self {
        self.variant(Variant::Primary)
    }
    pub fn ghost(self) -> Self {
        self.variant(Variant::Ghost)
    }
    pub fn solid(self) -> Self {
        self.variant(Variant::Solid)
    }
    pub fn danger(self) -> Self {
        self.variant(Variant::Danger)
    }
    pub fn outline(self) -> Self {
        self.variant(Variant::Outline)
    }
    pub fn size(mut self, s: Size) -> Self {
        self.size = s;
        self
    }
    pub fn small(self) -> Self {
        self.size(Size::Sm)
    }
    pub fn large(self) -> Self {
        self.size(Size::Lg)
    }
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn trailing(mut self, e: impl IntoElement) -> Self {
        self.trailing = Some(e.into_any_element());
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    pub fn full(mut self) -> Self {
        self.full = true;
        self
    }
    pub fn selected(mut self, s: bool) -> Self {
        self.selected = s;
        self
    }
    pub fn tooltip(mut self, s: impl Into<SharedString>) -> Self {
        self.tooltip = Some(s.into());
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx).clone();
        let (h, px_, text, icon_size, radius) = match self.size {
            Size::Sm => (28., 10., 12., 14., R_SMALL + 1.),
            Size::Md => (34., 13., 13., 15., R_CTRL - 2.),
            Size::Lg => (42., 18., 14., 16., R_CTRL),
        };
        let only_icon = self.label.as_ref().is_none_or(|l| l.is_empty());
        let (bg, fg, hover, border) = match self.variant {
            Variant::Primary => (transparent_black(), hsla(0., 0., 1., 1.), hsla(0., 0., 1., 0.08), None),
            Variant::Solid => (t.ink, t.card, t.ink_2, None),
            Variant::Secondary => (t.raised, t.ink, t.sunken, Some(t.line)),
            Variant::Ghost => (if self.selected { t.sunken } else { transparent_black() }, if self.selected { t.ink } else { t.ink_2 }, t.hover, None),
            Variant::Danger => (t.tones.danger.0, t.tones.danger.1, t.tones.danger.0.opacity(0.7), None),
            Variant::Outline => (transparent_black(), t.ink, t.hover, Some(t.line_strong)),
        };
        let disabled = self.disabled;
        let tooltip = self.tooltip.clone();
        div()
            .id(self.id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .h(px(h))
            .when(only_icon, |d| d.w(px(h)))
            .when(!only_icon, |d| d.px(px(px_)))
            .when(self.full, |d| d.w_full())
            .rounded(px(radius))
            .bg(bg)
            .when_some(border, |d, b| d.border_1().border_color(b))
            .text_size(px(text))
            .font_weight(FontWeight::MEDIUM)
            .text_color(fg)
            .whitespace_nowrap()
            .when(self.variant == Variant::Primary, |d| d.overflow_hidden().child(gradient_fill(radius)).child(gloss(radius)).shadow(t.lift()))
            .when(disabled, |d| d.opacity(0.45).cursor_not_allowed())
            .when(!disabled, |d| {
                d.cursor_pointer().hover(move |s| if matches!(bg.a, a if a == 0.0) { s.bg(hover) } else { s.opacity(0.92) }).active(|s| s.opacity(0.8))
            })
            .when_some(self.icon, |d, n| d.child(div().relative().child(icon(n, icon_size, fg))))
            .when_some(self.label.filter(|l| !l.is_empty()), |d, l| d.child(div().relative().child(l)))
            .when_some(self.trailing, |d, e| d.child(div().relative().child(e)))
            .when_some(tooltip, |d, tip| d.tooltip(move |_, cx| cx.new(|_| Tip(tip.clone())).into()))
            .when_some(self.on_click.filter(|_| !disabled), |d, f| d.on_click(move |e, w, cx| f(e, w, cx)))
    }
}

/// A small dark tooltip, the references' kind.
pub struct Tip(pub SharedString);
impl Render for Tip {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(7.))
            .bg(t.tooltip_bg)
            .text_color(t.tooltip_ink)
            .text_size(px(11.5))
            .font_family(FONT)
            .shadow(t.float())
            .child(self.0.clone())
    }
}

/// A segmented control: options on a sunken track, the chosen one raised on a tile that springs
/// across to it.
pub fn segmented<F>(id: &str, options: &[(&'static str, Option<&'static str>)], selected: usize, width: f32, on_pick: F, cx: &App) -> Stateful<Div>
where
    F: Fn(usize, &mut Window, &mut App) + Clone + 'static,
{
    let t = tokens(cx);
    let n = options.len().max(1) as f32;
    let seg = (width - 6.) / n;
    let mut track = div()
        .id(SharedString::from(format!("{id}-track")))
        .relative()
        .flex()
        .w(px(width))
        .h(px(32.))
        .p(px(3.))
        .rounded(px(10.))
        .bg(t.sunken)
        .child(
            div()
                .absolute()
                .top(px(3.))
                .h(px(26.))
                .w(px(seg))
                .rounded(px(8.))
                .bg(t.card)
                .shadow(t.lift())
                .with_spring(SharedString::from(format!("{id}-tile")), spring(motion::SNAPPY, px(3. + seg * selected as f32), cx), |d, x| d.left(x)),
        );
    for (i, (text, ic)) in options.iter().enumerate() {
        let on = i == selected;
        let f = on_pick.clone();
        let color = if on { t.ink } else { t.ink_3 };
        track = track.child(
            div()
                .id(SharedString::from(format!("{id}-{i}")))
                .relative()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(5.))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .cursor_pointer()
                .when_some(*ic, |d, n| d.child(icon(n, 13., color)))
                .child(*text)
                .on_click(move |_, w, cx| f(i, w, cx)),
        );
    }
    track
}

/// A switch whose knob springs across.
pub fn switch(id: impl Into<ElementId>, on: bool, on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static, cx: &App) -> Stateful<Div> {
    let t = tokens(cx);
    let id: ElementId = id.into();
    let knob_id = SharedString::from(format!("{id:?}-knob"));
    div()
        .id(id)
        .relative()
        .flex_none()
        .w(px(38.))
        .h(px(22.))
        .rounded_full()
        .bg(if on { t.accent } else { t.sunken })
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .top(px(2.))
                .size(px(18.))
                .rounded_full()
                .bg(hsla(0., 0., 1., 1.))
                .shadow(t.lift())
                .with_spring(knob_id, spring(motion::SNAPPY, px(if on { 18. } else { 2. }), cx), |d, x| d.left(x)),
        )
        .on_click(move |_, w, cx| on_toggle(!on, w, cx))
}

// --- avatars -------------------------------------------------------------------------------

/// An agent's character, by roster position. niti4 has no blink frame.
pub fn avatar(index: usize, size: f32, ring: Option<Hsla>, t: &Tokens) -> Div {
    let n = index % 6 + 1;
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .bg(t.agent(index).opacity(0.16))
        .when_some(ring, |d, c| d.border_2().border_color(c))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .child(img(SharedString::from(format!("avatars/niti{n}.png"))).size(px(size * 0.86)).object_fit(ObjectFit::Contain))
}

// --- meters --------------------------------------------------------------------------------

/// A thin progress bar filled with the gradient; the fill springs to its width.
pub fn progress(id: impl Into<ElementId>, pct: f32, height: f32, cx: &App) -> Div {
    let t = tokens(cx);
    let pct = pct.clamp(0.0, 100.0);
    div().relative().w_full().h(px(height)).rounded_full().bg(t.sunken).overflow_hidden().child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .h_full()
            .rounded_full()
            .overflow_hidden()
            .child(gradient_fill(height / 2.))
            .with_spring(id, spring(motion::SMOOTH, pct, cx), |d, v| d.w(relative(v.max(0.0) / 100.0))),
    )
}

/// A dot-matrix meter: `filled` of `total` dots in reading order, along the gradient.
pub fn dot_grid(total: usize, filled: usize, cols: usize, dot: f32, gap: f32, t: &Tokens) -> Div {
    let mut grid = div().flex().flex_wrap().gap(px(gap)).w(px(cols as f32 * (dot + gap)));
    for i in 0..total {
        let on = i < filled;
        let f = if total > 1 { i as f32 / (total - 1) as f32 } else { 0.0 };
        let color = if on { lerp_grad(&t.grad, f) } else { t.sunken };
        grid = grid.child(div().size(px(dot)).rounded_full().bg(color));
    }
    grid
}

/// A colour along the gradient, 0 → 1.
pub fn lerp_grad(stops: &[Hsla; 4], f: f32) -> Hsla {
    let f = f.clamp(0.0, 1.0) * 3.0;
    let i = (f.floor() as usize).min(2);
    let k = f - i as f32;
    let (a, b) = (stops[i].to_rgb(), stops[i + 1].to_rgb());
    Rgba { r: a.r + (b.r - a.r) * k, g: a.g + (b.g - a.g) * k, b: a.b + (b.b - a.b) * k, a: 1.0 }.into()
}

/// A small ring that empties as a deadline approaches (an approval's auto-deny).
pub fn countdown_ring(frac: f32, size: f32, color: Hsla, track: Hsla) -> impl IntoElement {
    let frac = frac.clamp(0.0, 1.0);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let c = bounds.center();
            let r = size / 2.0 - 2.0;
            let mut path = PathBuilder::stroke(px(2.5));
            path.move_to(point(c.x + px(r), c.y));
            path.arc_to(point(px(r), px(r)), px(0.), false, true, point(c.x - px(r), c.y));
            path.arc_to(point(px(r), px(r)), px(0.), false, true, point(c.x + px(r), c.y));
            if let Ok(p) = path.build() {
                window.paint_path(p, track);
            }
            if frac > 0.001 {
                let mut arc = PathBuilder::stroke(px(2.5));
                let start = -std::f32::consts::FRAC_PI_2;
                let steps = (frac * 48.0).ceil() as usize + 1;
                for s in 0..=steps {
                    let a = start + frac * std::f32::consts::TAU * (s as f32 / steps as f32);
                    let p = point(c.x + px(r * a.cos()), c.y + px(r * a.sin()));
                    if s == 0 { arc.move_to(p) } else { arc.line_to(p) }
                }
                if let Ok(p) = arc.build() {
                    window.paint_path(p, color);
                }
            }
        },
    )
    .size(px(size))
    .flex_none()
}

// --- empty states --------------------------------------------------------------------------

pub fn empty(icon_name: &str, title_text: impl Into<SharedString>, body: impl Into<SharedString>, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .py(px(48.))
        .child(div().size(px(52.)).rounded(px(16.)).bg(t.raised).flex().items_center().justify_center().child(icon(icon_name, 22., t.ink_3)))
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(t.ink).child(title_text.into()))
        .child(div().max_w(px(360.)).text_center().text_size(px(13.)).text_color(t.ink_3).child(body.into()))
}
