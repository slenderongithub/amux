//! niti, the desktop app. `niti-desktop [folder]` opens straight into a project.

use gpui::*;
use niti_desktop::ui::{app::AppView, assets, theme, workspace};
use std::path::PathBuf;

actions!(niti_app, [Quit]);

fn main() {
    let initial: Option<PathBuf> = std::env::args().nth(1).map(PathBuf::from).filter(|p| p.is_dir());
    gpui_platform::application().with_assets(assets::Assets).run(move |cx: &mut App| {
        gpui_component::init(cx);
        assets::load_fonts(cx);
        workspace::init_globals(cx);
        workspace::bind_keys(cx);
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.set_menus(vec![Menu { name: "niti".into(), items: vec![MenuItem::action("Quit niti", Quit)], disabled: false }]);

        let options = WindowOptions {
            titlebar: Some(TitlebarOptions { title: Some("niti".into()), appears_transparent: true, traffic_light_position: Some(point(px(18.), px(18.))) }),
            window_bounds: Some(WindowBounds::centered(None, size(px(1360.), px(880.)), cx)),
            window_min_size: Some(size(px(960.), px(640.))),
            app_id: Some("app.niti.desktop".into()),
            ..Default::default()
        };
        let window = cx.open_window(options, move |window, cx| {
            let pref = niti_desktop::ui::app::prefs(cx).appearance;
            theme::apply(theme::resolve_dark(pref, Some(window)), Some(window), cx);
            let view = cx.new(|cx| AppView::new(initial.clone(), window, cx));
            cx.new(|cx| gpui_component::Root::new(view, window, cx))
        });
        if let Err(e) = window {
            eprintln!("niti: could not open a window: {e}");
            cx.quit();
        }
        cx.activate(true);
    });
}
