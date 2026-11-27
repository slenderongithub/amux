//! niti's design tokens: the Electron app's (niti-app/src/renderer/src/styles/globals.css), so the
//! successor wears the same graphite neutrals and violet accent, light and dark. gpui-component
//! (a shadcn port) takes the same names, so its buttons, menus, dialogs and inputs match.
//!
//! Every colour in the UI comes from here; components never hold raw colours (CLAUDE.md, UI
//! rule 4). A new colour is a new token, in both appearances. No gradients (the owner).

use gpui::{App, Hsla, SharedString, Window, WindowAppearance, px, rgb, rgba};
use gpui_component::theme::{Theme, ThemeMode};

pub const FONT: &str = "Inter";
pub const MONO: &str = "JetBrains Mono";

/// shadcn's radius scale on niti's 0.75rem base.
pub const R_SM: f32 = 8.0;
pub const R_MD: f32 = 10.0;
pub const R_LG: f32 = 12.0;
pub const R_XL: f32 = 16.0;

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
    pub pink: Hsla,
    pub agents: [Hsla; 6],
    pub grid: Hsla,
    pub shadow: Hsla,
    pub scrim: Hsla,
}

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}
fn ca(hex: u32) -> Hsla {
    rgba(hex).into()
}

impl Tokens {
    /// The TUI's "obsidian light" neutrals with niti's violet.
    pub fn light() -> Tokens {
        Tokens {
            dark: false,
            background: c(0xfafafa),
            foreground: c(0x171717),
            card: c(0xffffff),
            popover: c(0xffffff),
            primary: c(0x5a46d8),
            primary_fg: c(0xffffff),
            secondary: c(0xf1f1f1),
            muted: c(0xf1f1f1),
            muted_fg: c(0x5f5f5f),
            accent: c(0xececec),
            destructive: c(0xb03a3a),
            destructive_fg: c(0xffffff),
            border: c(0xe3e3e3),
            input: c(0xd9d9d9),
            ring: c(0x5a46d8),
            sidebar: c(0xf3f3f3),
            sidebar_border: c(0xe3e3e3),
            sidebar_accent: c(0xe9e9e9),
            success: c(0x2b7a4b),
            warning: c(0x8a6212),
            info: c(0x1f6f82),
            plan: c(0x8a6212),
            pink: c(0xa3406e),
            agents: [c(0x1d5fd8), c(0x8a3fd8), c(0xc2410c), c(0x4f46e5), c(0xbe123c), c(0x0f766e)],
            grid: ca(0x1717170d),
            shadow: ca(0x0000001a),
            scrim: ca(0x00000052),
        }
    }

    /// The TUI's "obsidian" neutrals with niti's violet.
    pub fn dark() -> Tokens {
        Tokens {
            dark: true,
            background: c(0x111111),
            foreground: c(0xededed),
            card: c(0x161616),
            popover: c(0x1a1a1a),
            primary: c(0x9d8cff),
            primary_fg: c(0x0d0b1f),
            secondary: c(0x1c1c1c),
            muted: c(0x1c1c1c),
            muted_fg: c(0x8f8f8f),
            accent: c(0x212121),
            destructive: c(0xe5787a),
            destructive_fg: c(0x111111),
            border: c(0x262626),
            input: c(0x2e2e2e),
            ring: c(0x9d8cff),
            sidebar: c(0x0a0a0a),
            sidebar_border: c(0x1f1f1f),
            sidebar_accent: c(0x171717),
            success: c(0x7ec699),
            warning: c(0xe2bd7b),
            info: c(0x6fbfd4),
            plan: c(0xe2bd7b),
            pink: c(0xdc9cba),
            agents: [c(0x5b9dff), c(0xc084fc), c(0xfb923c), c(0x8b8cff), c(0xfb7185), c(0x2dd4bf)],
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

pub fn resolve_dark(pref: Appearance, window: Option<&Window>) -> bool {
    match pref {
        Appearance::Light => false,
        Appearance::Dark => true,
        Appearance::System => window.map(|w| matches!(w.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark)).unwrap_or(true),
    }
}

/// Puts the tokens in place and dresses gpui-component's theme in them.
pub fn apply(dark: bool, window: Option<&mut Window>, cx: &mut App) {
    let t = if dark { Tokens::dark() } else { Tokens::light() };
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, window, cx);
    {
        let th = Theme::global_mut(cx);
        th.font_family = SharedString::from(FONT);
        th.mono_font_family = SharedString::from(MONO);
        th.font_size = px(14.);
        th.mono_font_size = px(12.5);
        th.radius = px(R_MD);
        th.radius_lg = px(R_LG);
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
        k.primary = t.primary;
        k.primary_foreground = t.primary_fg;
        k.primary_hover = t.primary.opacity(0.9);
        k.primary_active = t.primary.opacity(0.8);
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
