//! The window: the design tokens (`theme`), niti's components (`kit`), and the screens built from
//! them, ported from the Electron app (niti-app/src/renderer). Nothing here talks to niti-core
//! except through `Workspace` and `TeamSetup`.

pub mod app;
pub mod approvals;
pub mod assets;
pub mod command;
pub mod dashboard;
pub mod demo;
pub mod editor;
pub mod graph;
pub mod harness;
pub mod kit;
pub mod model_parts;
pub mod models;
pub mod palette;
pub mod platform;
pub mod session;
pub mod settings;
pub mod setup;
pub mod shell;
pub mod tasks;
pub mod theme;
pub mod tokens_page;
pub mod workspace;

gpui::actions!(niti_app, [Quit]);

/// Every module's key bindings.
pub fn bind_keys(cx: &mut gpui::App) {
    app::bind_keys(cx);
    approvals::bind_keys(cx);
    command::bind_keys(cx);
    editor::bind_keys(cx);
    graph::bind_keys(cx);
    session::bind_keys(cx);
    setup::bind_keys(cx);
    workspace::bind_keys(cx);
    cx.bind_keys([gpui::KeyBinding::new("cmd-q", Quit, None)]);
}

/// Quits the app, stopping every engine it started first and waiting for them: `cx.quit()`
/// ends the process before any quit hook or drop runs, which left engines behind.
pub fn quit(cx: &mut gpui::App) {
    crate::core::process::stop_all();
    cx.quit();
}
