//! niti's design tokens (the November 2026 revamp): quiet warm neutrals for the chrome, a tinted rail
//! with the page set into it as a raised panel, large soft cards, and all the colour spent on data:
//! a vivid palette for agents, swimlanes, stacked bars and the context grid. Primary actions are
//! ink (black on light, white on dark). niti's accent is light blue (November 2026): a solid fill
//! with dark ink on it for the current page and selections, and a deeper blue for focus, links and
//! live state.
//!
//! Every colour in the UI comes from here; components never hold raw colours (CLAUDE.md, UI
//! rule 4). A new colour is a new token, in both appearances. No gradients (the owner).

use gpui::{App, Hsla, SharedString, Window, WindowAppearance, px, rgb, rgba};
use gpui_component::theme::{Theme, ThemeMode};

pub const FONT: &str = "Inter";
pub const MONO: &str = "JetBrains Mono";

/// The radius scale: soft and generous (the owner's reference, November 2026).
pub const R_SM: f32 = 10.0;
pub const R_MD: f32 = 12.0;
pub const R_LG: f32 = 16.0;
pub const R_XL: f32 = 20.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Primary,
    Info,
    Success,
    Warning,
    Danger,
    Plan,
    Pink,
}

#[derive(Clone, Debug)]
pub struct Tokens {
    pub dark: bool,
    pub background: Hsla,
    pub foreground: Hsla,
    pub card: Hsla,
    pub popover: Hsla,
    pub primary: Hsla,
    pub primary_fg: Hsla,
    /// niti's accent as a fill (the current page in the rail), and the ink set on it.
    pub brand: Hsla,
    pub brand_fg: Hsla,
    pub secondary: Hsla,
    pub muted: Hsla,
    pub muted_fg: Hsla,
    pub accent: Hsla,
    pub destructive: Hsla,
    pub destructive_fg: Hsla,
    pub border: Hsla,
    pub input: Hsla,
    pub ring: Hsla,
    pub sidebar: Hsla,
    pub sidebar_border: Hsla,
    pub sidebar_accent: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub info: Hsla,
    pub plan: Hsla,
    /// Plan mode as a fill (the composer's Plan tile), and the ink set on it.
    pub plan_fill: Hsla,
    pub plan_fg: Hsla,
    /// Ink on a solid tone fill (the fit label cut into a quantization card).
    pub on_tone: Hsla,
    pub pink: Hsla,
    pub agents: [Hsla; 6],
    /// The data palette: blue, violet, magenta, orange, green, teal, pink, amber.
    pub data: [Hsla; 8],
    /// The project graph's node groups, in the chosen accent's own scheme (graph_palette): the
    /// accent's hue first, the biggest folder wearing it.
    pub graph: [Hsla; 8],
    /// The page panel set into the rail.
    pub panel: Hsla,
    /// Primary actions: ink on light, paper on dark.
    pub ink: Hsla,
    pub ink_fg: Hsla,
    /// The agents' bodies (avatar N wears faces[N]) and their eyes, the same in both appearances.
    pub faces: [Hsla; 6],
    pub eye: Hsla,
    /// niti's logo: the ink tile and the web on it, the same in both appearances.
    pub logo_tile: Hsla,
    pub logo_web: Hsla,
    /// The dark tooltip pill, in both appearances.
    pub tip: Hsla,
    pub tip_fg: Hsla,
    pub grid: Hsla,
    pub shadow: Hsla,
    pub scrim: Hsla,
}

/// The agents' colours: blue circle, violet squircle, orange triangle, teal hexagon, pink clover,
/// yellow arch (assets/avatars).
const FACES: [u32; 6] = [0x3b7bf6, 0x8b5cf6, 0xf2820c, 0x12b5a2, 0xec4899, 0xe5b80b];

/// The title bar's height (shell.rs), which overlays like the toasts are placed below.
pub const TITLE_BAR_H: f32 = 52.;

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}
fn ca(hex: u32) -> Hsla {
    rgba(hex).into()
}

impl Tokens {
    /// The TUI's "obsidian light" neutrals with niti's light blue.
    pub fn light() -> Tokens {
        Tokens {
            dark: false,
            background: c(0xfafaf9),
            foreground: c(0x141414),
            card: c(0xffffff),
            popover: c(0xffffff),
            primary: c(0x1f6fd1),
            primary_fg: c(0xffffff),
            brand: c(0x9fd0ff),
            brand_fg: c(0x0b1d33),
            secondary: c(0xf2f2ef),
            muted: c(0xf1f1ee),
            muted_fg: c(0x6b6b66),
            accent: c(0xededea),
            destructive: c(0xd93a3a),
            destructive_fg: c(0xffffff),
            border: c(0xe7e7e4),
            input: c(0xdcdcd7),
            ring: c(0x1f6fd1),
            sidebar: c(0xf2f2f0),
            sidebar_border: c(0xe3e3de),
            sidebar_accent: c(0xe6e6e1),
            success: c(0x16a34a),
            warning: c(0xd97706),
            info: c(0x2f6fe4),
            plan: c(0xd97706),
            plan_fill: c(0xffd866),
            plan_fg: c(0x2b2000),
            on_tone: c(0xffffff),
            pink: c(0xdb2777),
            agents: [c(0x2f6fe4), c(0x8b5cf6), c(0xea6c0a), c(0x4f46e5), c(0xe11d48), c(0x0d9488)],
            data: [c(0x3b7bf6), c(0x8b5cf6), c(0xc026d3), c(0xf08c0b), c(0x10b981), c(0x14b8a6), c(0xec4899), c(0xeab308)],
            graph: graph_palette(Accent::Sky, false, c(0xfafaf9)),
            panel: c(0xfcfcfb),
            ink: c(0x141414),
            ink_fg: c(0xffffff),
            faces: FACES.map(c),
            eye: c(0x141414),
            logo_tile: c(0x141414),
            logo_web: c(0xffffff),
            tip: c(0x141414),
            tip_fg: c(0xfafafa),
            grid: ca(0x1414140c),
            shadow: ca(0x0000000f),
            scrim: ca(0x00000052),
        }
    }

    /// The TUI's "obsidian" neutrals with niti's light blue.
    pub fn dark() -> Tokens {
        Tokens {
            dark: true,
            background: c(0x161616),
            foreground: c(0xf2f2f0),
            card: c(0x1b1b1b),
            popover: c(0x1c1c1c),
            primary: c(0x8ec8ff),
            primary_fg: c(0x0b1d33),
            brand: c(0x8ec8ff),
            brand_fg: c(0x0b1d33),
            secondary: c(0x202020),
            muted: c(0x222222),
            muted_fg: c(0x8c8c8c),
            accent: c(0x262626),
            destructive: c(0xf87171),
            destructive_fg: c(0x111111),
            border: c(0x2a2a2a),
            input: c(0x323232),
            ring: c(0x8ec8ff),
            sidebar: c(0x111111),
            sidebar_border: c(0x222222),
            sidebar_accent: c(0x1d1d1d),
            success: c(0x4ade80),
            warning: c(0xfbbf24),
            info: c(0x60a5fa),
            plan: c(0xfbbf24),
            plan_fill: c(0xfcd34d),
            plan_fg: c(0x2b2000),
            on_tone: c(0x111111),
            pink: c(0xf472b6),
            agents: [c(0x6ea8fe), c(0xc084fc), c(0xfb923c), c(0x8b8cff), c(0xfb7185), c(0x2dd4bf)],
            data: [c(0x6ea8fe), c(0xa78bfa), c(0xd946ef), c(0xf59e0b), c(0x10b981), c(0x2dd4bf), c(0xf472b6), c(0xfacc15)],
            graph: graph_palette(Accent::Sky, true, c(0x161616)),
            panel: c(0x161616),
            ink: c(0xf5f5f3),
            ink_fg: c(0x111111),
            faces: FACES.map(c),
            eye: c(0x141414),
            logo_tile: c(0x141414),
            logo_web: c(0xffffff),
            tip: c(0x2c2c2c),
            tip_fg: c(0xf5f5f3),
            grid: ca(0xededed09),
            shadow: ca(0x00000066),
            scrim: ca(0x0000008c),
        }
    }

    /// A tone's ink; its chip fill is the ink at a low alpha (`tint`).
    pub fn tone(&self, t: Tone) -> Hsla {
        match t {
            Tone::Neutral => self.muted_fg,
            Tone::Primary => self.primary,
            Tone::Info => self.info,
            Tone::Success => self.success,
            Tone::Warning => self.warning,
            Tone::Danger => self.destructive,
            Tone::Plan => self.plan,
            Tone::Pink => self.pink,
        }
    }

    /// The tokens for an appearance, wearing the chosen accent: its pastel as the selection fill,
    /// a deeper shade of it for focus, links and live state in light (the pastel itself in dark).
    pub fn with_accent(dark: bool, accent: Accent) -> Tokens {
        let mut t = if dark { Tokens::dark() } else { Tokens::light() };
        let (light, dk, deep, ink) = accent.hex();
        let fill = c(if dark { dk } else { light });
        t.brand = fill;
        t.brand_fg = c(ink);
        if dark {
            t.primary = fill;
            t.primary_fg = c(ink);
            t.ring = fill;
        } else {
            t.primary = c(deep);
            t.ring = c(deep);
        }
        t.graph = graph_palette(accent, dark, t.background);
        t
    }

    pub fn data(&self, index: usize) -> Hsla {
        self.data[index % self.data.len()]
    }

    pub fn agent(&self, index: usize) -> Hsla {
        self.agents[index % self.agents.len()]
    }
}

/// The colour at `pct` percent over transparent: the TUI's Tint(c), CSS's color-mix.
pub fn tint(c: Hsla, pct: f32) -> Hsla {
    c.opacity(pct / 100.0)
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

/// niti's accent, chosen in Settings → Appearance: soft pastels, light blue by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Sky,
    Iris,
    Lilac,
    Mauve,
    Rose,
    Coral,
    Peach,
    Sand,
    Butter,
    Lime,
    Mint,
    Sage,
    Aqua,
}

impl Accent {
    /// Round the colour wheel, from the default.
    pub const ALL: [Accent; 13] = [Accent::Sky, Accent::Iris, Accent::Lilac, Accent::Mauve, Accent::Rose, Accent::Coral, Accent::Peach, Accent::Sand, Accent::Butter, Accent::Lime, Accent::Mint, Accent::Sage, Accent::Aqua];

    pub fn label(self) -> &'static str {
        match self {
            Accent::Sky => "Sky",
            Accent::Iris => "Iris",
            Accent::Lilac => "Lilac",
            Accent::Mauve => "Mauve",
            Accent::Rose => "Rose",
            Accent::Coral => "Coral",
            Accent::Peach => "Peach",
            Accent::Sand => "Sand",
            Accent::Butter => "Butter",
            Accent::Lime => "Lime",
            Accent::Mint => "Mint",
            Accent::Sage => "Sage",
            Accent::Aqua => "Aqua",
        }
    }

    /// The fill in light, the fill in dark, the deep shade for light, and the ink set on the fill.
    fn hex(self) -> (u32, u32, u32, u32) {
        match self {
            Accent::Sky => (0x9fd0ff, 0x8ec8ff, 0x1f6fd1, 0x0b1d33),
            Accent::Iris => (0xb9c3ff, 0xaab6ff, 0x4453c8, 0x121a40),
            Accent::Lilac => (0xcdbdff, 0xc2b0ff, 0x6a4fd6, 0x1c1238),
            Accent::Mauve => (0xe6b8f0, 0xdcaaf0, 0x9a3fb0, 0x2c0f33),
            Accent::Rose => (0xffbcd2, 0xffadc7, 0xc22e67, 0x360a1b),
            Accent::Coral => (0xffb3a7, 0xffa597, 0xc5402c, 0x3a0e07),
            Accent::Peach => (0xffc7a1, 0xffbd92, 0xc0560f, 0x341703),
            Accent::Sand => (0xecd5b0, 0xe6cca3, 0x8a6330, 0x2b1f0d),
            Accent::Butter => (0xffe28f, 0xffdc7d, 0x8f6400, 0x2b2000),
            Accent::Lime => (0xd4ee9a, 0xcbe98a, 0x5b7d12, 0x1c2805),
            Accent::Mint => (0xa9e8c6, 0x98e0b8, 0x18834f, 0x0a2818),
            Accent::Sage => (0xc3d9c0, 0xb5d0b2, 0x4d7449, 0x142313),
            Accent::Aqua => (0xa3e6e8, 0x92dfe2, 0x0e7f87, 0x052628),
        }
    }

    /// The swatch for this accent in the current appearance, and the ink on it.
    pub fn swatch(self, dark: bool) -> (Hsla, Hsla) {
        let (light, dk, _, ink) = self.hex();
        (c(if dark { dk } else { light }), c(ink))
    }
}

/// The project graph's palette for an accent: eight hues 45° apart, starting at the accent's own
/// and then nearest it first, so every accent has a scheme of its own and the biggest folders
/// stay in its family. Saturation follows the accent's (Sand and Sage give a muted graph, Rose a
/// lively one). Each colour is then darkened (light) or lightened (dark) until a node stands 3:1
/// against the canvas, WCAG's bar for graphics: a yellow at the accent's lightness washes out on
/// paper. Whole-wheel spacing keeps eight groups apart; the legend and hover name them too.
pub fn graph_palette(accent: Accent, dark: bool, canvas: Hsla) -> [Hsla; 8] {
    const STEPS: [f32; 8] = [0., 45., -45., 90., -90., 135., -135., 180.];
    let (_, _, deep, _) = accent.hex();
    let base = c(deep);
    let sat = base.s.clamp(0.38, 0.72);
    STEPS.map(|deg| {
        let mut col = gpui::hsla((base.h + deg / 360.).rem_euclid(1.), sat, if dark { 0.68 } else { 0.5 }, 1.);
        for _ in 0..25 {
            if contrast(col, canvas) >= 3. {
                break;
            }
            col.l = (col.l + if dark { 0.02 } else { -0.02 }).clamp(0.05, 0.95);
        }
        col
    })
}

/// WCAG contrast ratio between two opaque colours.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let lum = |c: Hsla| {
        let r = c.to_rgb();
        let lin = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(r.r) + 0.7152 * lin(r.g) + 0.0722 * lin(r.b)
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

pub fn resolve_dark(pref: Appearance, window: Option<&Window>) -> bool {
    match pref {
        Appearance::Light => false,
        Appearance::Dark => true,
        Appearance::System => window.map(|w| matches!(w.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark)).unwrap_or(true),
    }
}

/// Puts the tokens in place and dresses gpui-component's theme in them.
pub fn apply(dark: bool, window: Option<&mut Window>, cx: &mut App) {
    let accent = cx.try_global::<super::app::PrefsGlobal>().map(|p| p.0.accent).unwrap_or_default();
    let t = Tokens::with_accent(dark, accent);
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, window, cx);
    {
        let th = Theme::global_mut(cx);
        th.font_family = SharedString::from(FONT);
        th.mono_font_family = SharedString::from(MONO);
        th.font_size = px(14.);
        th.mono_font_size = px(12.5);
        th.radius = px(R_SM);
        th.radius_lg = px(R_LG);
        // Toasts sit inside the page panel's top-right corner: below the app's own title bar (taller
        // than the 34px gpui-component assumes, so they overlapped it) and in from its right edge.
        th.notification.margins = gpui_component::Edges { top: px(TITLE_BAR_H + 12.), right: px(20.), bottom: px(20.), left: px(20.) };
        th.shadow = true;
        let k = &mut th.colors;
        k.background = t.background;
        k.foreground = t.foreground;
        k.border = t.border;
        k.input = t.input;
        k.muted = t.muted;
        k.muted_foreground = t.muted_fg;
        k.accent = t.accent;
        k.accent_foreground = t.foreground;
        // gpui-component's primary is the ink button (Approve, Send, Run); light blue stays ours.
        k.primary = t.ink;
        k.primary_foreground = t.ink_fg;
        k.primary_hover = t.ink.opacity(0.86);
        k.primary_active = t.ink.opacity(0.76);
        k.secondary = t.secondary;
        k.secondary_foreground = t.foreground;
        k.secondary_hover = t.accent;
        k.secondary_active = t.accent;
        k.danger = t.destructive;
        k.danger_foreground = t.destructive_fg;
        k.danger_hover = t.destructive.opacity(0.9);
        k.danger_active = t.destructive.opacity(0.8);
        k.success = t.success;
        k.warning = t.warning;
        k.info = t.info;
        k.popover = t.popover;
        k.popover_foreground = t.foreground;
        k.ring = t.ring;
        k.selection = t.primary.opacity(0.28);
        k.caret = t.primary;
        k.link = t.primary;
        k.link_hover = t.primary;
        k.link_active = t.primary;
        k.list = t.background;
        k.list_hover = t.accent;
        k.list_active = t.primary.opacity(0.12);
        k.list_active_border = t.primary;
        k.list_even = t.background;
        k.list_head = t.background;
        k.table = t.card;
        k.table_head = t.card;
        k.table_hover = t.accent;
        k.table_row_border = t.border;
        k.sidebar = t.sidebar;
        k.sidebar_border = t.sidebar_border;
        k.sidebar_accent = t.sidebar_accent;
        k.sidebar_foreground = t.foreground;
        k.sidebar_primary = t.primary;
        k.sidebar_primary_foreground = t.primary_fg;
        k.switch = t.input;
        k.switch_thumb = t.background;
        k.progress_bar = t.primary;
        k.slider_bar = t.primary;
        k.slider_thumb = t.background;
        k.scrollbar = gpui::transparent_black();
        k.scrollbar_thumb = t.foreground.opacity(0.14);
        k.scrollbar_thumb_hover = t.foreground.opacity(0.24);
        k.tab = gpui::transparent_black();
        k.tab_bar = t.muted;
        k.tab_active = t.background;
        k.tab_foreground = t.muted_fg;
        k.tab_active_foreground = t.foreground;
        k.tab_bar_segmented = t.muted;
        k.title_bar = t.sidebar;
        k.title_bar_border = t.sidebar_border;
        k.skeleton = t.muted;
        k.drag_border = t.primary;
        k.drop_target = t.primary.opacity(0.15);
        k.description_list_label = t.muted;
        k.description_list_label_foreground = t.muted_fg;
    }
    cx.set_global(Ui(t));
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_accent_has_its_own_graph_scheme_that_stands_on_the_canvas() {
        let mut firsts = Vec::new();
        for dark in [false, true] {
            for a in Accent::ALL {
                let t = Tokens::with_accent(dark, a);
                // Each node stands 3:1 on the canvas (WCAG 1.4.11, graphics).
                for col in t.graph {
                    assert!(contrast(col, t.background) >= 3., "{:?} dark={dark}: {col:?} on the canvas", a.label());
                }
                // The scheme starts at the accent's own hue.
                let (_, _, deep, _) = a.hex();
                assert!((t.graph[0].h - c(deep).h).abs() < 0.01, "{:?}", a.label());
                // Eight groups that can be told apart: no two hues closer than 40°.
                for i in 0..8 {
                    for j in i + 1..8 {
                        let d = (t.graph[i].h - t.graph[j].h).abs();
                        assert!(d.min(1. - d) * 360. > 40., "{:?}: {i} and {j}", a.label());
                    }
                }
                if !dark {
                    firsts.push(t.graph[0]);
                }
            }
        }
        // And no two accents wear the same scheme.
        for i in 0..firsts.len() {
            for j in i + 1..firsts.len() {
                assert_ne!(firsts[i], firsts[j]);
            }
        }
    }
}
