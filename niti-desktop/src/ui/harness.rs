//! The real app driving itself through everything it can do, asserting as it goes.
//!
//! - `NITI_DESKTOP_SMOKE=<goal>`: the checks. Every step prints `CHECK <name> ok` or
//!   `CHECK <name> FAIL <why>`, then `SMOKE OK` / `SMOKE FAIL`, and the app quits.
//!   scripts/smoke.ts runs it and fails on any FAIL, a panic, or a missing check.
//! - `NITI_DESKTOP_TOUR=1`: the same walk, in both appearances, stopping at every state worth
//!   seeing to print `SHOT <name>` and wait for a line on stdin while scripts/tour.ts
//!   photographs the window.
//!
//! What it covers, in order: every page idle; the palette, the model picker, the shortcuts and
//! Esc closing each; the rail collapsing and focus mode; Build ⇄ Plan; a real run with the
//! scripted model, answered through the approval dialog; the run's results on every page;
//! the session's focus, file tabs and output sheet; tasks as a list, as dependencies and a task's
//! sheet; the graph's project view, its agents view and back (the nodes must survive), and its
//! search; tokens this session and all time; models in all three tabs and a model's sheet; the
//! dashboard's inspector; every settings section; both appearances.
//!
//! None of it touches anything but the fixture project and its isolated state.

use gpui::*;
use std::io::{BufRead, Write};
use std::time::Duration;

use super::workspace::{Page, Workspace};

#[derive(Clone)]
pub struct Harness {
    pub goal: String,
    pub tour: bool,
    pub answered: usize,
    /// Demo mode (scripts/demo.ts): placeholder data, pictures and recordings for promotion.
    pub demo: bool,
}

impl Harness {
    pub fn from_env() -> Option<Harness> {
        if std::env::var("NITI_DESKTOP_DEMO").is_ok() {
            return Some(Harness { goal: String::new(), tour: true, answered: 0, demo: true });
        }
        if let Ok(goal) = std::env::var("NITI_DESKTOP_SMOKE") {
            return Some(Harness { goal, tour: false, answered: 0, demo: false });
        }
        std::env::var("NITI_DESKTOP_TOUR").ok().map(|_| Harness { goal: "build a tiny reddit replica".into(), tour: true, answered: 0, demo: false })
    }

    pub fn on_events(&mut self) {}
}

const ALL: [Page; 7] = [Page::Session, Page::Tasks, Page::Tokens, Page::Graph, Page::Dashboard, Page::Models, Page::Settings];

/// The walk's state: whether pictures are taken, and what failed.
struct Walk {
    tour: bool,
    fails: Vec<String>,
    checks: usize,
}

impl Walk {
    fn check(&mut self, name: &str, ok: bool, why: impl Into<String>) {
        self.checks += 1;
        if ok {
            println!("CHECK {name} ok");
        } else {
            let why = why.into();
            println!("CHECK {name} FAIL {why}");
            self.fails.push(format!("{name}: {why}"));
        }
        let _ = std::io::stdout().flush();
    }

    /// Brings the window forward: macOS doesn't draw a covered window, and views that load
    /// their data when drawn (the graph, the models) would wait forever behind another app.
    fn front(&self, cx: &mut AsyncApp) {
        cx.update(|cx| {
            cx.activate(true);
            if let Some(w) = cx.windows().first().copied() {
                let _ = w.update(cx, |_, window, _| window.activate_window());
            }
        });
    }

    /// Prints a shot name and waits for the photographer (tour only).
    async fn shot(&self, name: &str, cx: &mut AsyncApp) {
        if !self.tour {
            return;
        }
        // macOS stops drawing a covered window, so a picture of one is stale: bring it forward
        // first, then let springs settle and the frame land.
        cx.update(|cx| {
            cx.activate(true);
            if let Some(w) = cx.windows().first().copied() {
                let _ = w.update(cx, |_, window, _| window.activate_window());
            }
        });
        wait(650, cx).await;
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
}

async fn wait(ms: u64, cx: &mut AsyncApp) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

fn set_theme(dark: bool, cx: &mut AsyncApp) {
    cx.update(|cx| super::theme::apply(dark, None, cx));
}

/// Runs `f` on the workspace with its window (for the actions that need one: focus, inputs).
fn with_window(this: &WeakEntity<Workspace>, cx: &mut AsyncApp, f: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>)) {
    let Some(win) = cx.update(|cx| cx.windows().first().copied()) else { return };
    let _ = win.update(cx, |_, window, cx| {
        let _ = this.update(cx, |w, cx| f(w, window, cx));
    });
}

fn read<T>(this: &WeakEntity<Workspace>, cx: &mut AsyncApp, f: impl FnOnce(&Workspace, &App) -> T) -> Option<T> {
    this.read_with(cx, |w, cx| f(w, cx)).ok()
}

fn update(this: &WeakEntity<Workspace>, cx: &mut AsyncApp, f: impl FnOnce(&mut Workspace, &mut Context<Workspace>)) {
    let _ = this.update(cx, f);
}

/// Waits up to `ms` for `cond` to hold; true if it did.
async fn until(this: &WeakEntity<Workspace>, cx: &mut AsyncApp, ms: u64, cond: impl Fn(&Workspace, &App) -> bool) -> bool {
    let mut left = ms as i64;
    while left > 0 {
        if read(this, cx, |w, cx| cond(w, cx)).unwrap_or(false) {
            return true;
        }
        wait(100, cx).await;
        left -= 100;
    }
    false
}

async fn pages(walk: &mut Walk, this: &WeakEntity<Workspace>, cx: &mut AsyncApp, phase: &str) {
    let themes: Vec<bool> = if walk.tour || phase == "run" { vec![true, false] } else { vec![true] };
    for dark in themes {
        set_theme(dark, cx);
        let th = if dark { "dark" } else { "light" };
        for p in ALL {
            update(this, cx, |w, cx| w.go(p, cx));
            wait(450, cx).await;
            let on = read(this, cx, |w, _| w.page == p).unwrap_or(false);
            walk.check(&format!("page-{phase}-{}-{th}", p.title().to_lowercase()), on, "the page didn't change");
            println!("SMOKE page {p:?} {th}");
            walk.shot(&format!("{phase}-{}-{th}", p.title().to_lowercase()), cx).await;
        }
    }
    set_theme(true, cx);
    update(this, cx, |w, cx| w.go(Page::Session, cx));
}

pub fn start(cx: &mut Context<Workspace>) {
    cx.spawn(async move |this, cx| {
        let Ok(Some(h)) = this.read_with(cx, |w, _| w.harness.clone()) else { return };
        if h.demo {
            return demo_walk(this, cx).await;
        }
        let mut walk = Walk { tour: h.tour, fails: Vec::new(), checks: 0 };
        walk.front(cx);
        // The checks skip the window's growing into a project (AppView::fit_window), so the walk
        // sizes it to the workspace's own size: pictures at the size people use.
        with_window(&this, cx, |_, window, _| window.resize(size(px(1360.), px(880.))));
        wait(1200, cx).await;
        let online = until(&this, cx, 8000, |w, _| w.s.online && !w.s.order.is_empty()).await;
        walk.check("core-connected", online, "no team or no connection to the core");

        // 1. Every page, idle.
        pages(&mut walk, &this, cx, "idle").await;

        // 2. The overlays, each closed by Esc (the shell's Dismiss).
        for (name, open) in [("palette", 0), ("model-picker", 1), ("shortcuts", 2)] {
            update(&this, cx, |w, cx| {
                match open {
                    0 => w.palette_open = true,
                    1 => w.model_picker_open = true,
                    _ => w.shortcuts_open = true,
                }
                cx.notify();
            });
            wait(250, cx).await;
            let shown = read(&this, cx, |w, _| w.palette_open || w.model_picker_open || w.shortcuts_open).unwrap_or(false);
            walk.check(&format!("{name}-opens"), shown, "it didn't open");
            walk.shot(name, cx).await;
            with_window(&this, cx, |_, window, cx| window.dispatch_action(Box::new(super::workspace::Dismiss), cx));
            wait(200, cx).await;
            let closed = read(&this, cx, |w, _| !(w.palette_open || w.model_picker_open || w.shortcuts_open)).unwrap_or(false);
            walk.check(&format!("{name}-esc-closes"), closed, "Esc left it open");
        }

        // 3. The rail and the modes.
        update(&this, cx, |w, cx| w.toggle_sidebar(cx));
        wait(500, cx).await;
        walk.check("rail-collapses", read(&this, cx, |w, _| w.sidebar_collapsed).unwrap_or(false), "still expanded");
        walk.shot("rail-collapsed", cx).await;
        update(&this, cx, |w, cx| w.toggle_sidebar(cx));
        wait(300, cx).await;
        walk.check("rail-expands", read(&this, cx, |w, _| !w.sidebar_collapsed).unwrap_or(false), "still collapsed");
        update(&this, cx, |w, cx| {
            w.focus_mode = true;
            cx.notify();
        });
        wait(300, cx).await;
        walk.shot("focus-mode", cx).await;
        update(&this, cx, |w, cx| {
            w.focus_mode = false;
            cx.notify();
        });
        with_window(&this, cx, |_, window, cx| window.dispatch_action(Box::new(super::workspace::ToggleMode), cx));
        let plan = read(&this, cx, |w, _| w.mode == super::workspace::Mode::Plan).unwrap_or(false);
        with_window(&this, cx, |_, window, cx| window.dispatch_action(Box::new(super::workspace::ToggleMode), cx));
        let build = read(&this, cx, |w, _| w.mode == super::workspace::Mode::Build).unwrap_or(false);
        walk.check("build-plan-toggles", plan && build, "⇧⇥ didn't switch Build ⇄ Plan");

        // 4. A real run: two tasks, two writes, each behind an approval answered in the dialog.
        update(&this, cx, |w, cx| {
            println!("SMOKE sending: {}", h.goal);
            w.send(h.goal.clone(), cx);
        });
        let mut approvals = 0;
        let mut shot_running = false;
        for _ in 0..240 {
            wait(250, cx).await;
            let Some((pending, done, working)) = read(&this, cx, |w, _| (w.s.approvals.first().cloned(), w.s.summary.is_some() && !w.s.active, w.running())) else { break };
            if working && !shot_running {
                shot_running = true;
                walk.shot("run-working", cx).await;
            }
            if let Some(req) = pending {
                wait(400, cx).await;
                if approvals == 0 {
                    walk.shot("approval", cx).await;
                }
                approvals += 1;
                update(&this, cx, |w, cx| w.answer(true, Some("agent"), None, req.id, cx));
                wait(300, cx).await;
                continue;
            }
            if done {
                break;
            }
        }
        let (ok, diffs, tasks, done_tasks, tokens) = read(&this, cx, |w, _| {
            let diffs = w.s.ordered().flat_map(|a| a.items.iter()).filter(|i| matches!(i.kind, crate::state::reducer::ItemKind::Diff { .. })).count();
            let c = w.s.task_counts();
            (w.s.summary.as_ref().is_some_and(|s| s.ok), diffs, c.total, c.done, w.s.totals.input_tokens + w.s.totals.output_tokens)
        })
        .unwrap_or_default();
        println!("SMOKE run done: ok={ok} approvals={approvals} diffs={diffs} tasks={tasks}");
        walk.check("run-finishes-ok", ok, "the run did not finish ok");
        walk.check("run-asked-approval", approvals >= 1, "no approval was requested");
        walk.check("run-wrote-files", diffs >= 1, "no diffs in any transcript");
        walk.check("run-tasks-done", tasks > 0 && done_tasks == tasks, format!("{done_tasks}/{tasks} tasks done"));
        walk.check("run-counted-tokens", tokens > 0.0, "no tokens counted");

        // 5. Every page with the run on it, both appearances.
        pages(&mut walk, &this, cx, "run").await;

        // 6. The session: one agent focused, a file as a tab and closed, the output sheet.
        update(&this, cx, |w, cx| {
            let first = w.s.order.first().cloned();
            w.go(Page::Session, cx);
            w.focus_agent(first, cx);
        });
        wait(300, cx).await;
        walk.check("session-focus-agent", read(&this, cx, |w, _| w.focused_agent.is_some()).unwrap_or(false), "no agent focused");
        walk.shot("session-focused", cx).await;
        update(&this, cx, |w, cx| w.view_file("src/a.ts", cx));
        wait(600, cx).await;
        walk.check("session-file-tab-opens", read(&this, cx, |w, _| w.active_file.as_deref() == Some("src/a.ts")).unwrap_or(false), "the file didn't open as a tab");
        walk.shot("session-file", cx).await;
        update(&this, cx, |w, cx| w.close_file("src/a.ts", cx));
        wait(200, cx).await;
        walk.check("session-file-tab-closes", read(&this, cx, |w, _| !w.open_files.iter().any(|f| f == "src/a.ts")).unwrap_or(false), "the tab stayed");
        update(&this, cx, |w, cx| {
            w.focus_agent(None, cx);
            w.show_help(cx);
        });
        wait(300, cx).await;
        walk.check("output-sheet-opens", read(&this, cx, |w, _| w.output.is_some()).unwrap_or(false), "no sheet");
        walk.shot("output-sheet", cx).await;
        with_window(&this, cx, |_, window, cx| window.dispatch_action(Box::new(super::workspace::Dismiss), cx));
        wait(200, cx).await;
        walk.check("output-sheet-esc-closes", read(&this, cx, |w, _| w.output.is_none()).unwrap_or(false), "Esc left it open");

        // 7. Tasks: the list, the dependencies, a task's sheet.
        update(&this, cx, |w, cx| {
            w.go(Page::Tasks, cx);
            w.tasks_ui.graph = true;
            cx.notify();
        });
        wait(500, cx).await;
        walk.shot("tasks-dependencies", cx).await;
        let first_task = read(&this, cx, |w, _| w.s.tasks.first().map(|t| t.id.clone())).flatten();
        update(&this, cx, |w, cx| {
            w.tasks_ui.graph = false;
            w.tasks_ui.open = first_task.clone();
            cx.notify();
        });
        wait(500, cx).await;
        walk.check("task-sheet-opens", read(&this, cx, |w, _| w.tasks_ui.open.is_some()).unwrap_or(false), "no sheet");
        walk.shot("task-sheet", cx).await;
        update(&this, cx, |w, cx| {
            w.tasks_ui.open = None;
            cx.notify();
        });

        // 8. The graph: the project, the agents, the project again (its nodes must come back),
        //    and the search.
        walk.front(cx);
        update(&this, cx, |w, cx| w.go(Page::Graph, cx));
        let project = until(&this, cx, 4000, |w, cx| super::graph::probe_for_harness(w, cx).is_some_and(|(a, n, _)| !a && n > 0)).await;
        walk.check("graph-project-has-nodes", project, "no file nodes");
        update(&this, cx, |w, cx| super::graph::set_mode_for_harness(w, true, cx));
        let n_agents = read(&this, cx, |w, _| w.s.order.len()).unwrap_or(0);
        let agents = until(&this, cx, 3000, |w, cx| super::graph::probe_for_harness(w, cx).is_some_and(|(a, n, _)| a && n == w.s.order.len())).await;
        walk.check("graph-agents-has-every-agent", agents, format!("expected {n_agents} agent nodes"));
        walk.shot("graph-agents", cx).await;
        update(&this, cx, |w, cx| super::graph::set_mode_for_harness(w, false, cx));
        let back = until(&this, cx, 3000, |w, cx| super::graph::probe_for_harness(w, cx).is_some_and(|(a, n, _)| !a && n > 0)).await;
        walk.check("graph-project-again-keeps-nodes", back, "the nodes vanished after Agents → Project");
        with_window(&this, cx, |w, window, cx| super::graph::search_for_harness(w, "a", window, cx));
        let hits = until(&this, cx, 2000, |w, cx| super::graph::probe_for_harness(w, cx).is_some_and(|(_, _, h)| h > 0)).await;
        walk.check("graph-search-finds", hits, "typing in search found nothing");
        walk.shot("graph-search", cx).await;
        with_window(&this, cx, |w, window, cx| super::graph::search_for_harness(w, "", window, cx));

        // 9. Tokens, all time (the heatmap).
        update(&this, cx, |w, cx| {
            w.go(Page::Tokens, cx);
            w.tok.all_time = true;
            super::tokens_page::load(w, cx);
            cx.notify();
        });
        let stats = until(&this, cx, 5000, |w, _| matches!(w.tok.stats, Some(Ok(_)))).await;
        walk.check("tokens-all-time-loads", stats, "the history didn't load");
        walk.shot("tokens-all-time", cx).await;
        update(&this, cx, |w, cx| {
            w.tok.all_time = false;
            cx.notify();
        });

        // 10. Models: the three tabs, a model's sheet, at the narrowest window.
        walk.front(cx);
        update(&this, cx, |w, cx| w.go(Page::Models, cx));
        wait(300, cx).await;
        for tab in ["recommended", "all", "installed"] {
            update(&this, cx, |w, cx| super::models::act_for_harness(w, tab, cx));
            let loaded = until(&this, cx, 6000, |w, cx| super::models::probe_for_harness(w, cx).is_some_and(|(t, _, e, _, _, l)| t == tab && (e.is_some() || !l))).await;
            let err = read(&this, cx, |w, cx| super::models::probe_for_harness(w, cx).and_then(|p| p.2)).flatten();
            walk.check(&format!("models-{tab}-loads"), loaded && err.is_none(), err.unwrap_or_else(|| "still loading".into()));
            walk.shot(&format!("models-{tab}"), cx).await;
        }
        update(&this, cx, |w, cx| super::models::act_for_harness(w, "all", cx));
        wait(800, cx).await;
        update(&this, cx, |w, cx| super::models::act_for_harness(w, "open-first", cx));
        let sheet = until(&this, cx, 3000, |w, cx| super::models::probe_for_harness(w, cx).is_some_and(|p| p.4)).await;
        walk.check("models-sheet-opens", sheet, "no sheet");
        walk.shot("models-sheet", cx).await;
        update(&this, cx, |w, cx| super::models::act_for_harness(w, "close", cx));
        // The narrowest window a project can have (app::Fit::Workspace's minimum): the Models
        // header must still be one line (the picture shows it).
        with_window(&this, cx, |_, window, _| window.resize(size(px(1100.), px(680.))));
        wait(600, cx).await;
        walk.shot("models-narrowest-window", cx).await;
        update(&this, cx, |w, cx| w.go(Page::Session, cx));
        wait(500, cx).await;
        walk.shot("session-narrowest-window", cx).await;
        update(&this, cx, |w, cx| w.go(Page::Models, cx));
        with_window(&this, cx, |_, window, _| window.resize(size(px(1360.), px(880.))));

        // 11. The dashboard's inspector.
        update(&this, cx, |w, cx| {
            w.go(Page::Dashboard, cx);
            w.dash.inspect = w.s.order.first().cloned();
            cx.notify();
        });
        wait(400, cx).await;
        walk.check("dashboard-inspector-opens", read(&this, cx, |w, _| w.dash.inspect.is_some()).unwrap_or(false), "no inspector");
        walk.shot("dashboard-inspector", cx).await;
        update(&this, cx, |w, cx| {
            w.dash.inspect = None;
            cx.notify();
        });

        // 12. Every settings section.
        for s in super::settings::sections() {
            with_window(&this, cx, |w, window, cx| super::settings::open_section(w, s, window, cx));
            wait(500, cx).await;
            let on = read(&this, cx, |w, _| w.page == Page::Settings).unwrap_or(false);
            walk.check(&format!("settings-{}", format!("{s:?}").to_lowercase()), on, "settings didn't open");
            println!("SMOKE settings {s:?}");
            walk.shot(&format!("settings-{}", format!("{s:?}").to_lowercase()), cx).await;
        }

        println!("SMOKE checks {}", walk.checks);
        if walk.fails.is_empty() {
            println!("SMOKE OK");
        } else {
            println!("SMOKE FAIL — {}", walk.fails.join("; "));
        }
        cx.update(super::quit);
    })
    .detach();
}

/// Prints `VIDEO <name> <seconds>` and waits for the recorder to start, then plays `beats` of the
/// live scene (and whatever `step` does on each beat: change pages, open things) for the
/// recording's length.
async fn record(walk: &Walk, this: &WeakEntity<Workspace>, cx: &mut AsyncApp, name: &str, secs: u64, beat0: &mut u64, step: impl Fn(u64, &mut Workspace, &mut Context<Workspace>)) {
    walk.shot("", cx).await; // bring the window forward
    let line = format!("VIDEO {name} {secs}");
    cx.background_executor()
        .spawn(async move {
            println!("{line}");
            let _ = std::io::stdout().flush();
            let mut l = String::new();
            let _ = std::io::stdin().lock().read_line(&mut l);
        })
        .await;
    let beats = secs * 1000 / 350;
    for i in 0..beats {
        *beat0 += 1;
        let b = *beat0;
        update(this, cx, |w, cx| {
            if i % 2 == 0 {
                super::demo::tick(w, b, cx);
            }
            step(i, w, cx);
        });
        wait(350, cx).await;
    }
    wait(800, cx).await;
}

/// The demo: fill the app, photograph every page in both appearances, then record the scenes.
async fn demo_walk(this: WeakEntity<Workspace>, cx: &mut AsyncApp) {
    let walk = Walk { tour: true, fails: Vec::new(), checks: 0 };
    let six = until(&this, cx, 15000, |w, _| w.s.online && w.s.order.len() >= 6).await;
    if !six {
        println!("DEMO FAIL the six-agent team never arrived");
        cx.update(super::quit);
        return;
    }
    with_window(&this, cx, |_, window, _| window.resize(size(px(1600.), px(1000.))));
    update(&this, cx, |w, cx| {
        w.go(Page::Models, cx);
        w.go(Page::Graph, cx);
        w.go(Page::Session, cx);
    });
    wait(800, cx).await;
    update(&this, cx, super::demo::fill);
    let mut beat = 0u64;
    for _ in 0..6 {
        beat += 1;
        let b = beat;
        update(&this, cx, |w, cx| super::demo::tick(w, b, cx));
    }
    wait(1500, cx).await;

    // NITI_DESKTOP_DEMO=live: no pictures; the scene keeps moving until the window is closed, for
    // recording by hand.
    if std::env::var("NITI_DESKTOP_DEMO").is_ok_and(|v| v == "live") {
        let mut last = None;
        loop {
            beat += 1;
            let b = beat;
            let alive = this
                .update(cx, |w, cx| {
                    // The engine's own catalogue can land when Models opens; put the demo's back.
                    if w.page == Page::Models && last != Some(Page::Models) {
                        super::demo::catalog_again(w, cx);
                    }
                    last = Some(w.page);
                    super::demo::tick(w, b, cx);
                })
                .is_ok();
            if !alive {
                return;
            }
            wait(700, cx).await;
        }
    }

    // Pictures: every page, both appearances, and the views worth a picture of their own.
    for dark in [true, false] {
        set_theme(dark, cx);
        let th = if dark { "dark" } else { "light" };
        for p in ALL {
            update(&this, cx, |w, cx| {
                w.go(p, cx);
                if p == Page::Models {
                    super::demo::catalog_again(w, cx);
                }
            });
            wait(if p == Page::Graph { 2500 } else { 700 }, cx).await;
            walk.shot(&format!("{}-{th}", p.title().to_lowercase()), cx).await;
        }
        update(&this, cx, |w, cx| {
            w.go(Page::Graph, cx);
            super::graph::set_mode_for_harness(w, true, cx);
        });
        wait(2500, cx).await;
        walk.shot(&format!("graph-agents-{th}"), cx).await;
        update(&this, cx, |w, cx| super::graph::set_mode_for_harness(w, false, cx));
        update(&this, cx, |w, cx| {
            w.go(Page::Tasks, cx);
            w.tasks_ui.graph = true;
            cx.notify();
        });
        wait(700, cx).await;
        walk.shot(&format!("tasks-dependencies-{th}"), cx).await;
        update(&this, cx, |w, cx| {
            w.tasks_ui.graph = false;
            w.go(Page::Tokens, cx);
            w.tok.all_time = true;
            cx.notify();
        });
        wait(900, cx).await;
        walk.shot(&format!("tokens-all-time-{th}"), cx).await;
        update(&this, cx, |w, cx| {
            w.tok.all_time = false;
            let id = w.s.order.get(1).cloned();
            w.go(Page::Session, cx);
            w.focus_agent(id, cx);
        });
        wait(700, cx).await;
        walk.shot(&format!("session-focused-{th}"), cx).await;
        update(&this, cx, |w, cx| {
            w.focus_agent(None, cx);
            w.go(Page::Dashboard, cx);
            w.dash.inspect = w.s.order.first().cloned();
            cx.notify();
        });
        wait(700, cx).await;
        walk.shot(&format!("dashboard-inspector-{th}"), cx).await;
        update(&this, cx, |w, cx| {
            w.dash.inspect = None;
            w.go(Page::Models, cx);
            super::demo::catalog_again(w, cx);
            super::models::act_for_harness(w, "open-first", cx);
        });
        wait(900, cx).await;
        walk.shot(&format!("models-sheet-{th}"), cx).await;
        update(&this, cx, |w, cx| {
            super::models::act_for_harness(w, "close", cx);
            w.go(Page::Session, cx);
            w.palette_open = true;
            cx.notify();
        });
        wait(500, cx).await;
        walk.shot(&format!("palette-{th}"), cx).await;
        update(&this, cx, |w, cx| {
            w.palette_open = false;
            if !w.sidebar_collapsed {
                w.toggle_sidebar(cx);
            }
            cx.notify();
        });
        wait(700, cx).await;
        walk.shot(&format!("session-rail-collapsed-{th}"), cx).await;
        update(&this, cx, |w, cx| {
            if w.sidebar_collapsed {
                w.toggle_sidebar(cx);
            }
            cx.notify();
        });
    }
    set_theme(true, cx);

    // Recordings (not with NITI_DESKTOP_DEMO=photos).
    if std::env::var("NITI_DESKTOP_DEMO").is_ok_and(|v| v == "photos") {
        println!("DEMO OK");
        cx.update(super::quit);
        return;
    }
    update(&this, cx, |w, cx| w.go(Page::Session, cx));
    record(&walk, &this, cx, "session-live", 12, &mut beat, |_, _, _| {}).await;
    update(&this, cx, |w, cx| w.go(Page::Graph, cx));
    wait(600, cx).await;
    update(&this, cx, |w, cx| super::graph::set_mode_for_harness(w, true, cx));
    record(&walk, &this, cx, "graph-agents-live", 10, &mut beat, |_, _, _| {}).await;
    update(&this, cx, |w, cx| super::graph::set_mode_for_harness(w, false, cx));
    record(&walk, &this, cx, "graph-project", 8, &mut beat, |_, _, _| {}).await;
    update(&this, cx, |w, cx| w.go(Page::Dashboard, cx));
    record(&walk, &this, cx, "dashboard-live", 10, &mut beat, |_, _, _| {}).await;
    update(&this, cx, |w, cx| w.go(Page::Session, cx));
    record(&walk, &this, cx, "walkthrough", 24, &mut beat, |i, w, cx| {
        // A page every ~2.5s, through the whole app, the rail collapsing halfway.
        let order = [Page::Session, Page::Tasks, Page::Tokens, Page::Graph, Page::Dashboard, Page::Models, Page::Settings, Page::Session];
        if i % 7 == 0 {
            let p = order[((i / 7) as usize).min(order.len() - 1)];
            w.go(p, cx);
            if p == Page::Models {
                super::demo::catalog_again(w, cx);
            }
        }
        if i == 34 || i == 48 {
            w.toggle_sidebar(cx);
        }
    })
    .await;
    set_theme(false, cx);
    update(&this, cx, |w, cx| w.go(Page::Session, cx));
    record(&walk, &this, cx, "session-live-light", 10, &mut beat, |_, _, _| {}).await;
    set_theme(true, cx);

    println!("DEMO OK");
    cx.update(super::quit);
}
