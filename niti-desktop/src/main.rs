//! niti, the desktop app. `niti-desktop [folder]` opens straight into a project.

use gpui::*;
use niti_desktop::ui::{self, app, assets, workspace};
use std::path::PathBuf;

fn main() {
    let initial: Option<PathBuf> = std::env::args().nth(1).map(PathBuf::from).filter(|p| p.is_dir());
    gpui_platform::application().with_assets(assets::Assets).run(move |cx: &mut App| {
        gpui_component::init(cx);
        assets::load_fonts(cx);
        workspace::init_globals(cx);
        ui::bind_keys(cx);
        cx.on_action(|_: &ui::Quit, cx| ui::quit(cx));
        // Any other way out (the last window closing, the system) still stops the engines.
        cx.on_app_quit(|_| async { niti_desktop::core::process::stop_all() }).detach();
        cx.on_action(|_: &workspace::NewWindow, cx| app::open_window(None, cx));
        workspace::set_menus(cx);
        if let Some(png) = assets::bytes("brand/dock.png") {
            ui::platform::set_dock_icon(png);
        }
        app::open_window(initial.clone(), cx);
        cx.activate(true);
    });
}
