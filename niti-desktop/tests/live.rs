//! The app's own client (core::api, core::sse) and reducer (state::reducer) driven against a real
//! niti-core and the repo's scripted model (scripts/e2e/fakellm.ts): the routes and flows the UI
//! uses, through the same code the UI runs. No network, no cost. Needs `bun` on PATH.
//!   cargo test --test live -- --nocapture

use futures::StreamExt;
use niti_desktop::core::{api::Api, process::Core, sse, types::*};
use niti_desktop::state::reducer::{ItemKind, SessionState, Touch};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(serde::Deserialize)]
struct Fx {
    project: String,
    env: HashMap<String, String>,
}

fn until(state: &Arc<Mutex<SessionState>>, secs: u64, what: &str, pred: impl Fn(&SessionState) -> bool) -> bool {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(secs) {
        if pred(&state.lock().unwrap()) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("  (timed out waiting for {what})");
    false
}

#[test]
fn live_core_flows() {
    if niti_desktop::core::process::which("bun").is_none() {
        eprintln!("skipping: bun is not installed");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut fx_proc = Command::new("bun")
        .arg(dir.join("scripts/fixture.ts"))
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("bun scripts/fixture.ts");
    let mut line = String::new();
    BufReader::new(fx_proc.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let fx: Fx = serde_json::from_str(line.trim()).expect("fixture json");

    let core = Core::with_env(PathBuf::from(&fx.project), fx.env.clone());
    let info = core.start().expect("core starts");
    let api = Api::new(&info.url, &info.token);
    let state = Arc::new(Mutex::new(SessionState::from_session(api.session().unwrap(), None)));
    let mut fails = Vec::new();
    let mut check = |name: &str, ok: bool, detail: String| {
        println!("{}  {name}{}", if ok { "PASS" } else { "FAIL" }, if ok { String::new() } else { format!("  — {detail}") });
        if !ok {
            fails.push(name.to_string());
        }
    };

    // The event stream into the reducer, as the app folds it, answering approvals as they come.
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<ServerEvent>();
    let stream = sse::open({ let api = api.clone(); move |from| api.events_url(from) }, 0, tx);
    let answered = Arc::new(Mutex::new(0usize));
    {
        let (state, api, answered) = (state.clone(), api.clone(), answered.clone());
        std::thread::spawn(move || {
            futures::executor::block_on(async {
                while let Some(e) = rx.next().await {
                    let mut batch = vec![e];
                    while let Ok(more) = rx.try_recv() {
                        batch.push(more);
                    }
                    let pending = {
                        let mut s = state.lock().unwrap();
                        s.apply_events(batch);
                        s.approvals.first().cloned()
                    };
                    if let Some(req) = pending {
                        *answered.lock().unwrap() += 1;
                        let _ = api.approve(true, Some("agent"), None, req.id);
                    }
                }
            })
        });
    }

    {
        let s = state.lock().unwrap();
        check("session: two agents, lead first", s.order == ["backend", "frontend"] && s.lead_id.as_deref() == Some("backend"), format!("{:?}", s.order));
    }
    let cmds: Vec<String> = api.commands().unwrap().into_iter().map(|c| c.name).collect();
    check("commands: the core's registry", ["rewind", "cost", "clear", "help"].iter().all(|c| cmds.iter().any(|x| x == c)), cmds.join(","));
    let prov = api.providers().unwrap();
    check("providers: a catalog", !prov.byok.is_empty(), String::new());

    api.save_credential("openai", "api", Some("sk-live-test"), None).unwrap();
    let creds = api.credentials().unwrap();
    check("auth: a saved key is listed, never echoed", creds.iter().any(|c| c.provider == "openai") && !format!("{creds:?}").contains("sk-live-test"), String::new());
    api.remove_credential("openai").unwrap();

    api.prompt("build a tiny reddit replica", "plan").unwrap();
    let planned = until(&state, 20, "plan", |s| s.tasks.len() == 2 && !s.active);
    check("plan: two tasks, nothing ran", planned && state.lock().unwrap().tasks.iter().all(|t| t.status == TaskStatus::Pending), String::new());

    api.prompt("build a tiny reddit replica", "build").unwrap();
    let ran = until(&state, 40, "run", |s| s.summary.is_some() && !s.active);
    {
        let s = state.lock().unwrap();
        check("run: a summary", ran && s.summary.as_ref().is_some_and(|x| x.ok), format!("{:?}", s.summary));
        check("run: every task done", s.tasks.iter().all(|t| t.status == TaskStatus::Done), format!("{:?}", s.tasks.iter().map(|t| t.status).collect::<Vec<_>>()));
        let asked = *answered.lock().unwrap();
        check("approval: writes were asked", asked >= 2, asked.to_string());
        let diffs = s.ordered().flat_map(|a| a.items.iter()).filter(|i| matches!(i.kind, ItemKind::Diff { .. })).count();
        check("transcript: writes became diffs", diffs >= 2, diffs.to_string());
        check("files: created files marked", s.touched.get("index.html") == Some(&Touch::Added), format!("{:?}", s.touched));
        check("usage: totals arrived", s.totals.input_tokens > 0.0, String::new());
        check("runs: recorded", s.runs.len() == 1, s.runs.len().to_string());
    }

    check("files: list", api.files().unwrap().iter().any(|f| f == "index.html"), String::new());
    check("file: content", api.file("src/b.ts").unwrap().contains("export const b"), String::new());
    let g = api.graph().unwrap();
    check("graph: an import edge", g.edges.iter().any(|e| e.from == "src/a.ts" && e.to == "src/b.ts"), String::new());
    check("stats: history", api.stats().unwrap().in_tokens > 0.0, String::new());
    check("checkpoints: one per write", api.checkpoints(30).unwrap().len() >= 2, String::new());
    check("worktree: off by default", !api.worktree().unwrap().is_active(), String::new());
    let cost = api.run_command("cost", "").unwrap();
    check("command: /cost answers", cost.ok && !cost.message.is_empty(), cost.message);

    api.run_command("clear", "").unwrap();
    let cleared = until(&state, 5, "clear", |s| s.status == "session cleared");
    check("clear: the transcript resets, the roster stays", cleared && state.lock().unwrap().order.len() == 2, String::new());

    stream.close();
    core.stop();
    drop(fx_proc.stdin.take());
    let _ = fx_proc.wait();
    assert!(fails.is_empty(), "failed: {fails:?}");
}
