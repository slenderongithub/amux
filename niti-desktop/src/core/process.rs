//! niti-core, launched exactly the way the Go TUI (tui/cmd/niti/main.go) and the Electron app
//! (niti-app/src/main/core.ts) do it: `<core> serve` with the project as cwd, in its own process
//! group, stderr into `.niti/core.log`, and the first stdout line as the handshake
//! `{"nitiServer":{url,token}}`. Trust is settled by the app's own prompt before this runs, so
//! the core gets NITI_TRUST=1 and never asks on a stdin it doesn't have.

use anyhow::{Context as _, Result, anyhow, bail};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Deserialize)]
pub struct ServerInfo {
    pub url: String,
    pub token: String,
}

#[derive(Debug, Clone)]
pub struct Launch {
    pub cmd: PathBuf,
    /// What comes before the subcommand ("serve", "trust check").
    pub args: Vec<String>,
    pub label: String,
}

// --- the user's environment ----------------------------------------------------------------

static USER_ENV: OnceLock<HashMap<String, String>> = OnceLock::new();

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn extra_paths() -> Vec<String> {
    let h = home();
    vec![
        "/opt/homebrew/bin".into(),
        "/opt/homebrew/sbin".into(),
        "/usr/local/bin".into(),
        h.join(".bun/bin").display().to_string(),
        h.join(".local/bin").display().to_string(),
        h.join("go/bin").display().to_string(),
    ]
}

fn login_shell_env() -> Option<HashMap<String, String>> {
    if cfg!(windows) {
        return None;
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let mark = "__NITI_ENV__";
    let mut child = Command::new(shell)
        .args(["-ilc", &format!("printf '{mark}'; env -0; printf '{mark}'")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let buf = match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(b) => b,
        Err(_) => {
            let _ = child.kill();
            return None;
        }
    };
    let _ = child.wait();
    let text = String::from_utf8_lossy(&buf);
    let body = text.split(mark).nth(1)?;
    Some(
        body.split('\0')
            .filter_map(|kv| kv.split_once('=').filter(|(k, _)| !k.is_empty()).map(|(k, v)| (k.to_string(), v.to_string())))
            .collect(),
    )
}

/// A macOS app launched from Finder or the Dock gets launchd's bare environment; niti-core reads
/// provider keys from env and its agents run `npm`, `go`, `bun`, so the core must see what a
/// terminal would. Read once from a login shell (the way VS Code does), with a widened PATH.
pub fn user_env() -> &'static HashMap<String, String> {
    USER_ENV.get_or_init(|| {
        let mut env: HashMap<String, String> = std::env::vars().collect();
        let from_terminal = env.contains_key("TERM_PROGRAM") || env.contains_key("TERM");
        if !from_terminal
            && let Some(shell) = login_shell_env() {
                env.extend(shell);
            }
        let mut parts: Vec<String> = env.get("PATH").map(|p| p.split(':').filter(|s| !s.is_empty()).map(String::from).collect()).unwrap_or_default();
        for p in extra_paths() {
            if !parts.contains(&p) {
                parts.push(p);
            }
        }
        env.insert("PATH".into(), parts.join(":"));
        env
    })
}

pub fn which(cmd: &str) -> Option<PathBuf> {
    let path = user_env().get("PATH")?;
    path.split(':').map(|d| Path::new(d).join(cmd)).find(|p| p.is_file())
}

/// The repo checkout this binary was built in, when it still has the engine's source: a dev run
/// uses `bun run <repo>/src/cli.ts`, like `npm run dev` in the Electron app.
fn repo_root() -> Option<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.parent()?.to_path_buf();
    root.join("src/cli.ts").is_file().then_some(root)
}

/// Inside a packaged `.app`, niti-core sits in `Contents/Resources/` beside the bundled llama.
fn bundled_core() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let name = if cfg!(windows) { "niti-core.exe" } else { "niti-core" };
    let dir = exe.parent()?;
    [dir.join(name), dir.join("../Resources").join(name)].into_iter().find(|p| p.is_file())
}

pub fn resolve_core() -> Option<Launch> {
    let env = user_env();
    let bun = env.get("NITI_BUN").map(PathBuf::from).or_else(|| which("bun")).unwrap_or_else(|| PathBuf::from("bun"));
    if let Some(entry) = env.get("NITI_CORE_ENTRY").filter(|e| !e.is_empty()) {
        return Some(Launch { cmd: bun, args: vec!["run".into(), entry.clone()], label: format!("bun run {entry}") });
    }
    if let Some(core) = bundled_core() {
        return Some(Launch { cmd: core.clone(), args: vec![], label: format!("bundled {}", core.display()) });
    }
    if let Some(repo) = repo_root() {
        let cli = repo.join("src/cli.ts");
        return Some(Launch { cmd: bun, args: vec!["run".into(), cli.display().to_string()], label: format!("bun run {} (dev)", cli.display()) });
    }
    which(if cfg!(windows) { "niti-core.exe" } else { "niti-core" }).map(|p| Launch { label: p.display().to_string(), cmd: p, args: vec![] })
}

pub fn core_label() -> String {
    resolve_core().map(|l| l.label).unwrap_or_else(|| "niti-core not found".into())
}

fn not_found() -> anyhow::Error {
    anyhow!("niti-core was not found. Install niti (npm i -g @slenderbuilds/niti) or set NITI_CORE_ENTRY.")
}

/// The llama-server `bun scripts/llama.ts` fetches into the repo's `resources/<arch>/llama/`
/// (gitignored), for a dev run that has no llama/ beside the core.
fn dev_llama() -> Option<PathBuf> {
    let repo = repo_root()?;
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
    let p = repo.join("resources").join(arch).join("llama/llama-server");
    p.is_file().then_some(p)
}

// --- trust ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TrustStatus {
    #[serde(default)]
    pub trusted: bool,
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub changed: bool,
}

fn run_short(args: &[&str], cwd: &Path) -> Result<(i32, String, String)> {
    let launch = resolve_core().ok_or_else(not_found)?;
    let out = Command::new(&launch.cmd)
        .args(&launch.args)
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(user_env())
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("running {}", launch.label))?;
    Ok((out.status.code().unwrap_or(1), String::from_utf8_lossy(&out.stdout).into(), String::from_utf8_lossy(&out.stderr).into()))
}

pub fn trust_check(root: &Path) -> Result<TrustStatus> {
    // Exit 1 means "not trusted", not failure: the JSON is on stdout either way.
    let (_, stdout, stderr) = run_short(&["trust", "check"], root)?;
    let last = stdout.trim().lines().last().unwrap_or("{}");
    let mut t: TrustStatus = serde_json::from_str(last).map_err(|_| {
        let why = if stderr.trim().is_empty() { stdout.trim() } else { stderr.trim() };
        anyhow!("niti-core trust check failed: {}", why.chars().take(400).collect::<String>())
    })?;
    if t.root.is_empty() {
        t.root = root.display().to_string();
    }
    Ok(t)
}

pub fn trust_grant(root: &Path) -> Result<()> {
    let (code, stdout, stderr) = run_short(&["trust", "grant"], root)?;
    if code != 0 {
        let why = if stderr.trim().is_empty() { stdout.trim() } else { stderr.trim() };
        bail!("niti-core trust grant failed: {}", why.chars().take(400).collect::<String>());
    }
    Ok(())
}

// --- the running core ----------------------------------------------------------------------

pub struct Core {
    pub root: PathBuf,
    child: Mutex<Option<Child>>,
    pub info: Mutex<Option<ServerInfo>>,
    /// Laid over the user's environment: the checks' isolation env (`NITI_AUTH_FILE`, …).
    extra_env: HashMap<String, String>,
}

impl Core {
    pub fn new(root: PathBuf) -> Arc<Core> {
        Core::with_env(root, HashMap::new())
    }

    pub fn with_env(root: PathBuf, extra_env: HashMap<String, String>) -> Arc<Core> {
        let core = Arc::new(Core { root, child: Mutex::new(None), info: Mutex::new(None), extra_env });
        if let Ok(mut live) = LIVE.lock() {
            live.retain(|w| w.strong_count() > 0);
            live.push(Arc::downgrade(&core));
        }
        core
    }

    pub fn log_path(&self) -> PathBuf {
        self.root.join(".niti").join("core.log")
    }

    pub fn log_tail(&self, lines: usize) -> String {
        let text = fs::read_to_string(self.log_path()).unwrap_or_default();
        let all: Vec<&str> = text.lines().collect();
        all[all.len().saturating_sub(lines)..].join("\n").trim().to_string()
    }

    /// Blocking: call from a background thread.
    pub fn start(&self) -> Result<ServerInfo> {
        if let (Some(info), true) = (self.info.lock().ok().and_then(|i| i.clone()), self.alive()) {
            return Ok(info);
        }
        let launch = resolve_core().ok_or_else(not_found)?;
        let mut env = user_env().clone();
        env.extend(self.extra_env.clone());
        env.insert("NITI_TRUST".into(), "1".into());
        if !env.contains_key("NITI_LLAMA_SERVER")
            && let Some(l) = dev_llama() {
                env.insert("NITI_LLAMA_SERVER".into(), l.display().to_string());
            }
        fs::create_dir_all(self.root.join(".niti")).ok();
        // Keep the previous run's log: after a crash, Restart must not erase the reason.
        let _ = fs::rename(self.log_path(), self.log_path().with_extension("log.1"));
        let log = File::create(self.log_path()).context("creating .niti/core.log")?;

        let mut cmd = Command::new(&launch.cmd);
        cmd.args(&launch.args)
            .arg("serve")
            .current_dir(&self.root)
            .env_clear()
            .envs(&env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(log.try_clone()?));
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Its own process group: stop() takes the agents' shells with it.
            cmd.process_group(0);
        }
        let mut child = cmd.spawn().with_context(|| format!("starting {}", launch.label))?;
        let stdout = child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?;
        *self.child.lock().map_err(|_| anyhow!("poisoned"))? = Some(child);

        let (tx, rx) = std::sync::mpsc::channel::<Result<ServerInfo>>();
        let log_path = self.log_path();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut first = String::new();
            let res = match reader.read_line(&mut first) {
                Ok(0) => Err(anyhow!("niti-core exited before it was ready")),
                Ok(_) => {
                    #[derive(Deserialize)]
                    struct Hs {
                        #[serde(rename = "nitiServer")]
                        niti_server: Option<ServerInfo>,
                    }
                    match serde_json::from_str::<Hs>(first.trim()).ok().and_then(|h| h.niti_server) {
                        Some(i) if !i.url.is_empty() => Ok(i),
                        _ => Err(anyhow!("unexpected first line from niti-core: {}", first.chars().take(200).collect::<String>())),
                    }
                }
                Err(e) => Err(anyhow!("reading niti-core's handshake: {e}")),
            };
            let _ = tx.send(res);
            // Anything after the handshake is diagnostics.
            if let Ok(mut log) = OpenOptions::new().append(true).open(&log_path) {
                for line in reader.lines().map_while(Result::ok) {
                    let _ = writeln!(log, "{line}");
                }
            }
        });

        let started = Instant::now();
        let res = loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(r) => break r,
                Err(_) if started.elapsed() > HANDSHAKE_TIMEOUT => break Err(anyhow!("niti-core did not start within {}s", HANDSHAKE_TIMEOUT.as_secs())),
                Err(_) => {
                    if !self.alive() {
                        std::thread::sleep(Duration::from_millis(150)); // let the log flush the reason
                        break Err(anyhow!("niti-core exited before it was ready.\n{}", self.log_tail(15)));
                    }
                }
            }
        };
        match res {
            Ok(info) => {
                *self.info.lock().map_err(|_| anyhow!("poisoned"))? = Some(info.clone());
                Ok(info)
            }
            Err(e) => {
                self.stop();
                Err(e)
            }
        }
    }

    pub fn alive(&self) -> bool {
        match self.child.lock() {
            Ok(mut c) => c.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))),
            Err(_) => false,
        }
    }

    /// SIGTERM to the whole group, SIGKILL after two seconds.
    pub fn stop(&self) {
        if let Ok(mut i) = self.info.lock() {
            *i = None;
        }
        let Some(mut child) = self.child.lock().ok().and_then(|mut c| c.take()) else { return };
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        #[cfg(unix)]
        {
            let pgid = child.id() as i32;
            // SAFETY: kill(2) on our own child's process group; no memory is touched.
            unsafe {
                libc::kill(-pgid, libc::SIGTERM);
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                if !matches!(child.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            // SAFETY: as above.
            unsafe {
                libc::kill(-pgid, libc::SIGKILL);
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }

    pub fn restart(&self) -> Result<ServerInfo> {
        self.stop();
        self.start()
    }
}

/// Every core this app started, so quitting can stop them all: a quit ends the process before a
/// window's drop (which stops its core on a thread) gets to run, and an engine left behind keeps
/// running with no window.
static LIVE: Mutex<Vec<std::sync::Weak<Core>>> = Mutex::new(Vec::new());

/// Stops every live core, together (each gets its SIGTERM, then two seconds, then SIGKILL).
pub fn stop_all() {
    let cores: Vec<Arc<Core>> = LIVE.lock().map(|l| l.iter().filter_map(|w| w.upgrade()).collect()).unwrap_or_default();
    let threads: Vec<_> = cores.into_iter().map(|c| std::thread::spawn(move || c.stop())).collect();
    for t in threads {
        let _ = t.join();
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.stop();
    }
}
