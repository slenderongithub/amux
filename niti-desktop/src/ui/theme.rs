//! niti's design language, "paper & ink": soft off-white (or near-black) grounds, white (or
//! charcoal) cards lifted by wide, neutral, low-opacity shadows, very round corners, pastel
//! status chips with a same-hue icon, and one signature: a grainy orange → coral → pink →
//! violet gradient that marks what is alive (the send button, a running agent, progress).
//! No glow: hover and selection are a crisp ring, a fill, or everything else fading back.
//!
//! Every colour in the UI comes from here; components never hold raw colours (CLAUDE.md, UI
//! rule 4). A new colour is a new token, in both appearances.

use gpui::{App, BoxShadow, Hsla, Rgba, SharedString, Window, WindowAppearance, point, px, rgb, rgba};
use gpui_component::theme::{Theme, ThemeMode};

pub const FONT: &str = "Inter";
pub const MONO: &str = "JetBrains Mono";

/// Radii: cards, controls, chips. Squircle-ish because they are large.
pub const R_CARD: f32 = 22.0;
pub const R_PANEL: f32 = 16.0;
pub const R_CTRL: f32 = 12.0;
pub const R_SMALL: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Info,
    Success,
    Warning,
    Danger,
    Violet,
    Pink,
}

#[derive(Clone, Debug)]
pub struct Tokens {
    pub dark: bool,
    /// The window's ground.
    pub ground: Hsla,
    /// A card on the ground.
    pub card: Hsla,
    /// Raised inside a card (a code block, an input, a hovered row).
    pub raised: Hsla,
    /// Pressed / selected fill.
    pub sunken: Hsla,
    pub hover: Hsla,
    pub line: Hsla,
    pub line_strong: Hsla,
    pub ink: Hsla,
    pub ink_2: Hsla,
    pub ink_3: Hsla,
    pub ink_4: Hsla,
    pub accent: Hsla,
    pub accent_ink: Hsla,
    pub ring: Hsla,
    pub selection: Hsla,
    /// The gradient's stops, in order.
    pub grad: [Hsla; 4],
    pub tones: ToneSet,
    pub agents: [Hsla; 6],
    pub add_bg: Hsla,
    pub add_hi: Hsla,
    pub del_bg: Hsla,
    pub del_hi: Hsla,
    pub add_ink: Hsla,
    pub del_ink: Hsla,
    pub shadow: Hsla,
    pub shadow_far: Hsla,
    pub scrim: Hsla,
    pub tooltip_bg: Hsla,
    pub tooltip_ink: Hsla,
}

#[derive(Clone, Debug)]
pub struct ToneSet {
    pub info: (Hsla, Hsla),
    pub success: (Hsla, Hsla),
    pub warning: (Hsla, Hsla),
    pub danger: (Hsla, Hsla),
    pub violet: (Hsla, Hsla),
    pub pink: (Hsla, Hsla),
    pub neutral: (Hsla, Hsla),
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}
fn ca(hex_rgba: u32) -> Hsla {
    rgba(hex_rgba).into()
}

impl Tokens {
    pub fn light() -> Tokens {
        Tokens {
            dark: false,
            ground: c(0xF2F2F0),
            card: c(0xFFFFFF),
            raised: c(0xF7F7F5),
            sunken: c(0xECECEA),
            hover: ca(0x0000000A),
            line: ca(0x0000000F),
            line_strong: ca(0x0000001F),
            ink: c(0x0E0E10),
            ink_2: c(0x4A4A50),
            ink_3: c(0x8A8A90),
            ink_4: c(0xB8B8BC),
            accent: c(0x5A46D8),
            accent_ink: c(0xFFFFFF),
            ring: c(0x5A46D8),
            selection: ca(0x5A46D833),
            grad: [c(0xFF7A2F), c(0xFF4F6D), c(0xE645B5), c(0x6B5BFF)],
            tones: ToneSet {
                // (fill, ink): a pastel chip and its same-hue text and icon.
                info: (c(0xE4F0FF), c(0x2563EB)),
                success: (c(0xDFF6E6), c(0x16A34A)),
                warning: (c(0xFFF1DB), c(0xD97706)),
                danger: (c(0xFDE4E4), c(0xDC2626)),
                violet: (c(0xEDE9FF), c(0x6D4EE8)),
                pink: (c(0xFCE7F3), c(0xDB2777)),
                neutral: (c(0xEDEDEB), c(0x5A5A60)),
            },
            agents: [c(0x6D4EE8), c(0x0EA5E9), c(0xF97316), c(0x16A34A), c(0xDB2777), c(0xCA8A04)],
            add_bg: ca(0x16A34A14),
            add_hi: ca(0x16A34A33),
            del_bg: ca(0xDC262612),
            del_hi: ca(0xDC26262E),
            add_ink: c(0x15803D),
            del_ink: c(0xB91C1C),
            shadow: ca(0x0000000D),
            shadow_far: ca(0x00000014),
            scrim: ca(0x0E0E1033),
            tooltip_bg: c(0x1A1A1D),
            tooltip_ink: c(0xF4F4F5),
        }
    }

    pub fn dark() -> Tokens {
        Tokens {
            dark: true,
            ground: c(0x0B0B0D),
            card: c(0x151517),
            raised: c(0x1C1C1F),
            sunken: c(0x232327),
            hover: ca(0xFFFFFF0D),
            line: ca(0xFFFFFF12),
            line_strong: ca(0xFFFFFF21),
            ink: c(0xF4F4F5),
            ink_2: c(0xC4C4C9),
            ink_3: c(0x8B8B93),
            ink_4: c(0x5A5A62),
            accent: c(0x9D8CFF),
            accent_ink: c(0x0B0B0D),
            ring: c(0x9D8CFF),
            selection: ca(0x9D8CFF40),
            grad: [c(0xFF8A3D), c(0xFF5C7A), c(0xEE5BC4), c(0x8676FF)],
            tones: ToneSet {
                info: (ca(0x3B82F626), c(0x7DB4FF)),
                success: (ca(0x22C55E24), c(0x6EE7A0)),
                warning: (ca(0xF59E0B26), c(0xFCC266)),
                danger: (ca(0xEF444428), c(0xFF8A8A)),
                violet: (ca(0x9D8CFF29), c(0xBCB0FF)),
                pink: (ca(0xEC489926), c(0xF9A8D4)),
                neutral: (ca(0xFFFFFF14), c(0xB4B4BB)),
            },
            agents: [c(0xA594FF), c(0x5CC8F5), c(0xFF9C5B), c(0x5EDB8C), c(0xF77FB9), c(0xF2C94C)],
            add_bg: ca(0x22C55E17),
            add_hi: ca(0x22C55E38),
            del_bg: ca(0xEF444417),
            del_hi: ca(0xEF444438),
            add_ink: c(0x86EFAC),
            del_ink: c(0xFCA5A5),
            shadow: ca(0x00000059),
            shadow_far: ca(0x00000080),
            scrim: ca(0x00000080),
            tooltip_bg: c(0xF4F4F5),
            tooltip_ink: c(0x0E0E10),
        }
    }

    pub fn tone(&self, t: Tone) -> (Hsla, Hsla) {
        let s = &self.tones;
        match t {
            Tone::Neutral => s.neutral,
            Tone::Info => s.info,
            Tone::Success => s.success,
            Tone::Warning => s.warning,
            Tone::Danger => s.danger,
            Tone::Violet => s.violet,
            Tone::Pink => s.pink,
        }
    }

    pub fn agent(&self, index: usize) -> Hsla {
        self.agents[index % self.agents.len()]
    }

    /// A card's lift: one tight contact shadow and one wide, soft, neutral one. Never coloured.
    pub fn lift(&self) -> Vec<BoxShadow> {
        vec![
            BoxShadow { color: self.shadow, offset: point(px(0.), px(1.)), blur_radius: px(2.), spread_radius: px(0.), inset: false },
            BoxShadow { color: self.shadow_far, offset: point(px(0.), px(12.)), blur_radius: px(32.), spread_radius: px(-8.), inset: false },
        ]
    }

    /// Something floating above the page: the composer, a sheet, the palette.
    pub fn float(&self) -> Vec<BoxShadow> {
        vec![
            BoxShadow { color: self.shadow, offset: point(px(0.), px(2.)), blur_radius: px(6.), spread_radius: px(0.), inset: false },
            BoxShadow { color: self.shadow_far, offset: point(px(0.), px(24.)), blur_radius: px(60.), spread_radius: px(-12.), inset: false },
        ]
    }
}

/// The tokens for the current appearance, kept as a GPUI global.
pub struct Ui(pub Tokens);
impl gpui::Global for Ui {}

pub fn tokens(cx: &App) -> &Tokens {
    &cx.global::<Ui>().0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

pub fn resolve_dark(pref: Appearance, window: Option<&Window>) -> bool {
    match pref {
        Appearance::Light => false,
        Appearance::Dark => true,
        Appearance::System => window.map(|w| matches!(w.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark)).unwrap_or(true),
    }
}

/// Puts the tokens in place and dresses gpui-component's theme in them, so its inputs, markdown,
/// menus and scrollbars wear the same palette as niti's own components.
pub fn apply(dark: bool, window: Option<&mut Window>, cx: &mut App) {
    let t = if dark { Tokens::dark() } else { Tokens::light() };
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, window, cx);
    {
        let th = Theme::global_mut(cx);
        th.font_family = SharedString::from(FONT);
        th.mono_font_family = SharedString::from(MONO);
        th.font_size = px(14.);
        th.mono_font_size = px(12.5);
        th.radius = px(R_CTRL);
        th.radius_lg = px(R_PANEL);
        th.shadow = true;
        let k = &mut th.colors;
        k.background = t.card;
        k.foreground = t.ink;
        k.border = t.line;
        k.input = t.line_strong;
        k.muted = t.raised;
        k.muted_foreground = t.ink_3;
        k.accent = t.hover;
        k.accent_foreground = t.ink;
        k.primary = t.ink;
        k.primary_foreground = t.card;
        k.primary_hover = t.ink_2;
        k.primary_active = t.ink_2;
        k.secondary = t.raised;
        k.secondary_foreground = t.ink;
        k.secondary_hover = t.sunken;
        k.secondary_active = t.sunken;
        k.popover = t.card;
        k.popover_foreground = t.ink;
        k.ring = t.ring;
        k.selection = t.selection;
        k.caret = t.accent;
        k.link = t.accent;
        k.link_hover = t.accent;
        k.link_active = t.accent;
        k.scrollbar = gpui::transparent_black();
        k.scrollbar_thumb = t.line_strong;
        k.scrollbar_thumb_hover = t.ink_4;
        k.list = t.card;
        k.list_hover = t.hover;
        k.list_active = t.tones.violet.0;
        k.list_active_border = t.accent;
        k.success = t.tones.success.1;
        k.danger = t.tones.danger.1;
        k.warning = t.tones.warning.1;
        k.info = t.tones.info.1;
        k.switch = t.sunken;
        k.progress_bar = t.accent;
        k.sidebar = t.card;
        k.title_bar = t.ground;
        k.tab_bar = t.raised;
        k.tab_active = t.card;
        k.tab_foreground = t.ink_3;
        k.tab_active_foreground = t.ink;
    }
    cx.set_global(Ui(t));
    cx.refresh_windows();
}

/// For the rare place that needs a colour as RGBA (a canvas paint).
pub fn rgba_of(h: Hsla) -> Rgba {
    h.to_rgb()
}
