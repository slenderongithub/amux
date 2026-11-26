//! Tool telemetry → words, ported from niti-app/.../lib/humanize.ts (itself from the TUI's
//! tui/internal/session/humanize.go and toolfeed.go), so every client describes the same call the
//! same way: `read_file {"path":"a.ts"}` → "Read a.ts".

use regex::Regex;
use std::sync::LazyLock;

fn str_field(key: &str) -> Regex {
    // Tolerates a payload cut mid-string (the core caps tool-call payloads).
    Regex::new(&format!(r#""{key}"\s*:\s*"((?:[^"\\]|\\.)*)"#)).expect("static regex")
}

static RE_PATH: LazyLock<Regex> = LazyLock::new(|| str_field("(?:path|file_path|filePath)"));
static RE_CMD: LazyLock<Regex> = LazyLock::new(|| str_field("command"));
static RE_Q: LazyLock<Regex> = LazyLock::new(|| str_field("(?:query|pattern|symbol)"));
static RE_KEY: LazyLock<Regex> = LazyLock::new(|| str_field("key"));
static RE_URL: LazyLock<Regex> = LazyLock::new(|| str_field("url"));
static RE_KEY_ERROR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)api[ _-]?key|\b(401|403)\b|unauthori[sz]ed|forbidden|invalid (x-api-key|credential|token)|authentication|no API key")
        .expect("static regex")
});
static RE_TASK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(starting|queued) (\S+?)(?: → (\S+))?: (.*)$").expect("static regex"));

fn tool_verb(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "read_file" => "Read",
        "write_file" => "Write",
        "edit" => "Edit",
        "list_dir" | "list_files" => "List",
        "glob" => "Find",
        "grep" | "search" => "Search",
        "shell" | "bash" => "Run",
        "remember" => "Remember",
        "recall" => "Recall",
        "todo" => "Plan",
        "hover" => "Inspect",
        "diagnostics" => "Check",
        "web_fetch" => "Fetch",
        "web_search" => "Search the web",
        "lookup" => "Look up",
        _ => return None,
    })
}

pub fn past_verb(verb: &str) -> String {
    match verb {
        "Run" => "Ran",
        "Write" => "Wrote",
        "Edit" => "Edited",
        "List" => "Listed",
        "Find" => "Found",
        "Search" => "Searched",
        "Check" => "Checked",
        "Inspect" => "Inspected",
        "Remember" => "Remembered",
        "Recall" => "Recalled",
        "Fetch" => "Fetched",
        "Search the web" => "Searched the web",
        "Look up" => "Looked up",
        other => other,
    }
    .to_string()
}

fn nouns(verb: &str) -> Option<(&'static str, &'static str)> {
    Some(match verb {
        "Run" => ("shell command", "shell commands"),
        "Read" => ("file", "files"),
        "List" => ("directory", "directories"),
        "Find" => ("pattern", "patterns"),
        "Search" => ("query", "queries"),
        "Check" => ("time", "times"),
        "Inspect" => ("symbol", "symbols"),
        _ => return None,
    })
}

fn unescape(s: &str) -> String {
    serde_json::from_str::<String>(&format!("\"{s}\"")).unwrap_or_else(|_| s.to_string())
}

/// Cut to `n` characters, with an ellipsis when anything was dropped.
pub fn truncate(s: &str, n: usize) -> String {
    let count = s.chars().count();
    if count <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn verb_for(tool: &str) -> String {
    if let Some(v) = tool_verb(tool) {
        return v.to_string();
    }
    let stripped = match tool.strip_prefix("mcp__") {
        Some(rest) => rest.split_once("__").map(|(_, t)| t).unwrap_or(rest),
        None => tool,
    };
    let words = stripped.replace('_', " ");
    let mut c = words.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// "Read src/a.ts", "Run npm test", "Search TODO".
pub fn describe_call(name: &str, args: &str) -> (String, String) {
    let verb = verb_for(name);
    if verb == "Run" {
        if let Ok(j) = serde_json::from_str::<serde_json::Value>(args) {
            if let Some(cmd) = j.get("command").and_then(|c| c.as_str()) {
                let rest: Vec<String> = j
                    .get("args")
                    .and_then(|a| a.as_array())
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                let full = format!("{} {}", cmd, rest.join(" "));
                return (verb, truncate(full.trim(), 90));
            }
        }
    }
    for re in [&*RE_PATH, &*RE_CMD, &*RE_Q, &*RE_URL, &*RE_KEY] {
        if let Some(m) = re.captures(args).and_then(|c| c.get(1)) {
            return (verb, unescape(m.as_str()));
        }
    }
    let target = if verb == "Run" { "a command".to_string() } else { String::new() };
    (verb, target)
}

/// "tool_call" start payloads are `name {json}`.
pub fn parse_call(payload: &str) -> (String, String) {
    match payload.split_once(' ') {
        Some((n, a)) => (n.to_string(), a.to_string()),
        None => (payload.to_string(), String::new()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteTone {
    Thought,
    Step,
    Warning,
    Error,
    Info,
    User,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub tone: NoteTone,
    pub text: String,
    pub key_error: bool,
}

/// A discrete (non-tool) event as a transcript note, or None to drop it.
pub fn note_for(kind: &str, payload: &str) -> Option<Note> {
    let p = payload.trim();
    if p.is_empty() {
        return None;
    }
    let note = |tone, text: String| Some(Note { tone, text, key_error: false });
    match kind {
        "error" => {
            let mut text = p.replacen(": error: Error:", ":", 1);
            if let Some(rest) = text.strip_prefix("error: ") {
                text = rest.to_string();
            }
            Some(Note { tone: NoteTone::Error, text, key_error: RE_KEY_ERROR.is_match(p) })
        }
        "warning" | "failover" => note(NoteTone::Warning, p.to_string()),
        "thought" => {
            if p.starts_with("received ") {
                return None;
            }
            if p.starts_with("verifying:") || p.starts_with("verification ") || p.starts_with("plan:") {
                return note(NoteTone::Step, p.to_string());
            }
            if let Some(m) = RE_TASK.captures(p) {
                let g = |i| m.get(i).map(|x| x.as_str()).unwrap_or("");
                let text = if g(1) == "queued" {
                    format!("{} → {}: {}", g(2), g(3), g(4))
                } else {
                    format!("{}: {}", g(2), g(4))
                };
                return note(NoteTone::Step, text);
            }
            note(NoteTone::Thought, p.to_string())
        }
        _ => note(NoteTone::Info, p.to_string()),
    }
}

pub fn fmt_dur(ms: i64) -> String {
    let ms = ms.max(0);
    if ms < 10_000 {
        return format!("{:.1}s", ms as f64 / 1000.0);
    }
    if ms < 60_000 {
        return format!("{}s", ms / 1000);
    }
    let m = ms / 60_000;
    if m < 60 {
        return format!("{}m{:02}s", m, (ms / 1000) % 60);
    }
    format!("{}h{:02}m", m / 60, m % 60)
}

/// A tool call's time, when it says something: a read takes a millisecond, and a column of
/// "0.0s" beside every read looks like a bug.
pub fn tool_dur(ms: Option<i64>) -> String {
    match ms {
        Some(ms) if ms >= 100 => fmt_dur(ms),
        _ => String::new(),
    }
}

/// One finished group of same-verb calls: "Read src/a.ts" alone, "Read 3 files" together.
pub fn group_label(verb: &str, n: usize, target: &str) -> String {
    let past = past_verb(verb);
    if n == 1 && !target.is_empty() {
        return format!("{past} {target}");
    }
    match nouns(verb) {
        None => format!("{past} ×{n}"),
        Some((one, many)) => format!("{past} {n} {}", if n == 1 { one } else { many }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_reads_and_runs() {
        assert_eq!(describe_call("read_file", r#"{"path":"src/a.ts"}"#), ("Read".into(), "src/a.ts".into()));
        assert_eq!(
            describe_call("shell", r#"{"command":"npm","args":["test"]}"#),
            ("Run".into(), "npm test".into())
        );
        assert_eq!(describe_call("shell", r#"{"command":"ls -la"#), ("Run".into(), "ls -la".into()));
        assert_eq!(describe_call("mcp__gh__list_issues", "{}").0, "List issues");
    }

    #[test]
    fn notes() {
        assert_eq!(note_for("thought", "received 3 bytes"), None);
        let n = note_for("error", "error: 401 unauthorized").unwrap();
        assert!(n.key_error);
        assert_eq!(n.text, "401 unauthorized");
        assert_eq!(note_for("thought", "starting t1: do it").unwrap().text, "t1: do it");
        assert_eq!(note_for("thought", "queued t1 → coder: do it").unwrap().text, "t1 → coder: do it");
    }

    #[test]
    fn labels_and_durations() {
        assert_eq!(group_label("Read", 3, ""), "Read 3 files");
        assert_eq!(group_label("Read", 1, "a.ts"), "Read a.ts");
        assert_eq!(fmt_dur(1500), "1.5s");
        assert_eq!(fmt_dur(125_000), "2m05s");
        assert_eq!(tool_dur(Some(3)), "");
        assert_eq!(truncate("abcdef", 4), "abc…");
    }
}
