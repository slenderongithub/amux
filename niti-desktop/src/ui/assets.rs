//! Icons (Solar Bold, by meaning: see assets/icons), the agents' avatars and the fonts,
//! embedded at build time (build.rs) and served to GPUI by path.

use gpui::{App, AssetSource, Result, SharedString};
use std::borrow::Cow;

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = ASSETS.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        // gpui-component's own icons (chevrons in its menus, the input's clear button).
        gpui_kit_assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out: Vec<SharedString> = ASSETS.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| SharedString::from(*p)).collect();
        out.extend(gpui_kit_assets::Assets.list(path)?);
        Ok(out)
    }
}

/// An embedded file's bytes.
pub fn bytes(path: &str) -> Option<&'static [u8]> {
    ASSETS.iter().find(|(p, _)| *p == path).map(|(_, b)| *b)
}

/// Registers Inter and JetBrains Mono for this process only.
pub fn load_fonts(cx: &mut App) {
    let fonts: Vec<Cow<'static, [u8]>> = ASSETS.iter().filter(|(p, _)| p.starts_with("fonts/") && p.ends_with(".ttf")).map(|(_, b)| Cow::Borrowed(*b)).collect();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        eprintln!("niti: could not load the bundled fonts: {e}");
    }
}
