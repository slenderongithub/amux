//! The real app driving itself, for the checks (the Electron app's hooks/use-smoke.ts):
//!
//! - `NITI_DESKTOP_SMOKE=<goal>`: every page idle, a real run answered through the approval
//!   dialog, every page again in both appearances, then a verdict line and quit.
//! - `NITI_DESKTOP_TOUR=1`: the same walk, stopping at every state worth seeing to print
//!   `SHOT <name>` and wait for a line on stdin, while scripts/tour.ts photographs the window.
//!
//! Neither touches anything but the fixture project and its isolated state.

use gpui::*;
use std::io::{BufRead, Write};
use std::time::Duration;

use super::workspace::{Page, Workspace};

#[derive(Clone)]
pub struct Harness {
    pub goal: String,
    pub tour: bool,
    pub answered: usize,
}

impl Harness {
    pub fn from_env() -> Option<Harness> {
        if let Ok(goal) = std::env::var("NITI_DESKTOP_SMOKE") {
            return Some(Harness { goal, tour: false, answered: 0 });
        }
        std::env::var("NITI_DESKTOP_TOUR").ok().map(|_| Harness { goal: "build a tiny reddit replica".into(), tour: true, answered: 0 })
    }

    pub fn on_events(&mut self) {}
}

const ALL: [Page; 7] = [Page::Session, Page::Tasks, Page::Tokens, Page::Graph, Page::Dashboard, Page::Models, Page::Settings];

/// Prints a shot name and waits for the photographer (tour only).
async fn shot(name: &str, tour: bool, cx: &mut AsyncApp) {
    if !tour {
        return;
    }
    // macOS stops drawing a covered window, so a picture of one is stale: bring it forward first.
    // Then let springs settle and the frame land before the picture.
    cx.update(|cx| {
        cx.activate(true);
        if let Some(w) = cx.windows().first().copied() {
            let _ = w.update(cx, |_, window, _| window.activate_window());
        }
    });
    cx.background_executor().timer(Duration::from_millis(650)).await;
    let name = name.to_string();
    cx.background_executor()
        .spawn(async move {
            println!("SHOT {name}");
            let _ = std::io::stdout().flush();
            let mut line = String::new();
            let _ = std::io::stdin().lock().read_line(&mut line);
        })
        .await;
}

async fn wait(ms: u64, cx: &mut AsyncApp) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

fn set_theme(dark: bool, cx: &mut AsyncApp) {
    cx.update(|cx| super::theme::apply(dark, None, cx));
}

pub fn start(cx: &mut Context<Workspace>) {
    cx.spawn(async move |this, cx| {
        let Ok(h) = this.read_with(cx, |w, _| w.harness.clone()) else { return };
        let Some(h) = h else { return };
        let tour = h.tour;
        let mut fails: Vec<String> = Vec::new();
        wait(1200, cx).await;

        // Idle: every page, both appearances in the tour.
        for dark in if tour { vec![true, false] } else { vec![true] } {
            set_theme(dark, cx);
            let th = if dark { "dark" } else { "light" };
            for p in ALL {
                let _ = this.update(cx, |w, cx| w.go(p, cx));
                wait(500, cx).await;
                shot(&format!("idle-{}-{th}", p.title().to_lowercase()), tour, cx).await;
                println!("SMOKE page {:?} {th}", p);
            }
            let _ = this.update(cx, |w, cx| w.go(Page::Session, cx));
        }
        set_theme(true, cx);
        // The palette and the shortcuts sheet.
        let _ = this.update(cx, |w, cx| {
            w.palette_open = true;
            cx.notify();
        });
        shot("palette", tour, cx).await;
        let _ = this.update(cx, |w, cx| {
            w.palette_open = false;
            w.shortcuts_open = true;
            cx.notify();
        });
        shot("shortcuts", tour, cx).await;
        let _ = this.update(cx, |w, cx| {
            w.shortcuts_open = false;
            w.model_picker_open = true;
            cx.notify();
        });
        shot("model-picker", tour, cx).await;
        let _ = this.update(cx, |w, cx| {
            w.model_picker_open = false;
            cx.notify();
        });

        // A real run: two tasks, two writes, each behind an approval.
        let _ = this.update(cx, |w, cx| {
            let g = h.goal.clone();
            println!("SMOKE sending: {g}");
            w.send(g, cx);
        });
        let mut approvals = 0;
        let mut shot_running = false;
        for _ in 0..240 {
            wait(250, cx).await;
            let Ok((pending, done, working)) = this.read_with(cx, |w, _| (w.s.approvals.first().cloned(), w.s.summary.is_some() && !w.s.active, w.running())) else { break };
            if working && !shot_running {
                shot_running = true;
                shot("run-working", tour, cx).await;
            }
            if let Some(req) = pending {
                wait(400, cx).await;
                if approvals == 0 {
                    shot("approval", tour, cx).await;
                }
                approvals += 1;
                let _ = this.update(cx, |w, cx| w.answer(true, Some("agent"), None, req.id, cx));
                wait(300, cx).await;
                continue;
            }
            if done {
                break;
            }
        }
        let Ok((ok, diffs, tasks)) = this.read_with(cx, |w, _| {
            let diffs = w.s.ordered().flat_map(|a| a.items.iter()).filter(|i| matches!(i.kind, crate::state::reducer::ItemKind::Diff { .. })).count();
            (w.s.summary.as_ref().is_some_and(|s| s.ok), diffs, w.s.tasks.len())
        }) else {
            return;
        };
        println!("SMOKE run done: ok={ok} approvals={approvals} diffs={diffs} tasks={tasks}");
        if !ok {
            fails.push("the run did not finish ok".into());
        }
        if approvals < 1 {
            fails.push("no approval was requested".into());
        }

        // Every page with a run on it, in both appearances.
        for dark in [true, false] {
            set_theme(dark, cx);
            let th = if dark { "dark" } else { "light" };
            for p in ALL {
                let _ = this.update(cx, |w, cx| w.go(p, cx));
                wait(500, cx).await;
                shot(&format!("run-{}-{th}", p.title().to_lowercase()), tour, cx).await;
                println!("SMOKE page {:?} {th}", p);
            }
        }
        set_theme(true, cx);
        // One agent focused, a file open as a tab, the graph's agents view.
        let _ = this.update(cx, |w, cx| {
            let first = w.s.order.first().cloned();
            w.go(Page::Session, cx);
            w.focus_agent(first, cx);
        });
        shot("session-focused", tour, cx).await;
        let _ = this.update(cx, |w, cx| w.view_file("src/a.ts", cx));
        wait(600, cx).await;
        shot("session-file", tour, cx).await;
        let _ = this.update(cx, |w, cx| {
            w.focus_agent(None, cx);
            w.go(Page::Graph, cx);
            super::graph::set_mode_for_harness(w, true, cx);
        });
        wait(900, cx).await;
        shot("graph-agents", tour, cx).await;
        let _ = this.update(cx, |w, cx| {
            super::graph::set_mode_for_harness(w, false, cx);
            w.go(Page::Session, cx);
            w.show_help(cx);
        });
        shot("output-sheet", tour, cx).await;
        let _ = this.update(cx, |w, cx| {
            w.output = None;
            cx.notify();
        });
        // The dashboard's agent inspector.
        let _ = this.update(cx, |w, cx| {
            w.go(Page::Dashboard, cx);
            w.dash.inspect = w.s.order.first().cloned();
            cx.notify();
        });
        shot("dashboard-inspector", tour, cx).await;
        let _ = this.update(cx, |w, cx| {
            w.dash.inspect = None;
            cx.notify();
        });
        // Tokens, all time: the heatmap and the history.
        let _ = this.update(cx, |w, cx| {
            w.go(Page::Tokens, cx);
            w.tok.all_time = true;
            super::tokens_page::load(w, cx);
            cx.notify();
        });
        cx.background_executor().timer(Duration::from_millis(900)).await;
        shot("tokens-all-time", tour, cx).await;
        let _ = this.update(cx, |w, cx| {
            w.tok.all_time = false;
            if !w.sidebar_collapsed {
                w.toggle_sidebar(cx);
            }
            cx.notify();
        });
        shot("rail-collapsed", tour, cx).await;
        let _ = this.update(cx, |w, cx| {
            if w.sidebar_collapsed {
                w.toggle_sidebar(cx);
            }
            cx.notify();
        });
        // Every settings section.
        for s in super::settings::sections() {
            let Some(win) = cx.update(|cx| cx.windows().first().copied()) else { break };
            let _ = win.update(cx, |_, window, cx| {
                let _ = this.update(cx, |w, cx| super::settings::open_section(w, s, window, cx));
            });
            wait(500, cx).await;
            shot(&format!("settings-{}", format!("{s:?}").to_lowercase()), tour, cx).await;
            println!("SMOKE settings {s:?}");
        }

        if fails.is_empty() {
            println!("SMOKE OK");
        } else {
            println!("SMOKE FAIL — {}", fails.join("; "));
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}
