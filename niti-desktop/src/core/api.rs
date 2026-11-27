//! A typed client for every niti-core route the app uses (src/server/server.ts). Errors come back
//! as a JSON `{error}` body with status >= 400. Calls block, so the UI runs them on GPUI's
//! background executor (`AppState::call`), never on the main thread.

use anyhow::{Result, anyhow};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::time::Duration;

use super::types::*;

#[derive(Clone)]
pub struct Api {
    pub url: String,
    pub token: String,
    agent: ureq::Agent,
}

fn agent(timeout: Duration) -> ureq::Agent {
    let config = ureq::Agent::config_builder().timeout_global(Some(timeout)).http_status_as_error(false).build();
    ureq::Agent::new_with_config(config)
}

fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct Ok_ {
    pub ok: bool,
    pub note: Option<String>,
    pub message: Option<String>,
    /// POST /credentials: the agents that picked the new key up right away.
    pub agents: Vec<String>,
}

impl Api {
    pub fn new(url: &str, token: &str) -> Api {
        Api { url: url.trim_end_matches('/').to_string(), token: token.to_string(), agent: agent(Duration::from_secs(30)) }
    }

    pub fn events_url(&self, from: i64) -> String {
        format!("{}/events?from={from}&token={}", self.url, enc(&self.token))
    }

    fn req<T: DeserializeOwned>(&self, method: &str, path: &str, body: Option<Value>, timeout: Option<Duration>) -> Result<T> {
        let agent = match timeout {
            Some(t) => agent(t),
            None => self.agent.clone(),
        };
        let url = format!("{}{}", self.url, path);
        let auth = format!("Bearer {}", self.token);
        let res = match (method, body) {
            ("GET", _) => agent.get(&url).header("authorization", &auth).call(),
            ("DELETE", _) => agent.delete(&url).header("authorization", &auth).call(),
            (_, b) => agent
                .post(&url)
                .header("authorization", &auth)
                .content_type("application/json")
                .send(b.unwrap_or_else(|| json!({})).to_string()),
        };
        let mut res = res.map_err(|e| match e {
            ureq::Error::Timeout(_) => anyhow!("{method} {path} timed out"),
            e => anyhow!("cannot reach niti-core ({e})"),
        })?;
        let status = res.status().as_u16();
        let text = res.body_mut().read_to_string().unwrap_or_default();
        if status >= 400 {
            let msg = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(String::from))
                .unwrap_or_else(|| if text.is_empty() { format!("HTTP {status}") } else { text.clone() });
            return Err(anyhow!(msg));
        }
        let text = if text.trim().is_empty() { "null".to_string() } else { text };
        serde_json::from_str(&text).map_err(|e| anyhow!("{method} {path}: unexpected reply ({e})"))
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.req("GET", path, None, None)
    }
    fn post<T: DeserializeOwned>(&self, path: &str, body: Value) -> Result<T> {
        self.req("POST", path, Some(body), None)
    }

    pub fn session(&self) -> Result<SessionInfo> {
        self.post("/session", json!({}))
    }
    pub fn prompt(&self, text: &str, mode: &str) -> Result<Value> {
        self.post("/prompt", json!({ "text": text, "mode": mode }))
    }
    pub fn cancel(&self) -> Result<Value> {
        self.post("/cancel", json!({}))
    }
    pub fn message_agent(&self, id: &str, text: &str) -> Result<Value> {
        self.post(&format!("/agents/{}/message", enc(id)), json!({ "text": text }))
    }
    pub fn interrupt_agent(&self, id: &str, text: &str) -> Result<Value> {
        self.post(&format!("/agents/{}/interrupt", enc(id)), json!({ "text": text }))
    }
    pub fn commands(&self) -> Result<Vec<CommandInfo>> {
        #[derive(serde::Deserialize)]
        struct R {
            commands: Vec<CommandInfo>,
        }
        Ok(self.get::<R>("/commands")?.commands)
    }
    pub fn run_command(&self, name: &str, args: &str) -> Result<CommandResult> {
        self.req("POST", &format!("/commands/{}", enc(name)), Some(json!({ "args": args })), Some(Duration::from_secs(120)))
    }
    pub fn graph(&self) -> Result<FileGraph> {
        self.get("/graph")
    }
    pub fn stats(&self) -> Result<Stats> {
        self.get("/stats")
    }
    pub fn checkpoints(&self, limit: usize) -> Result<Vec<Checkpoint>> {
        #[derive(serde::Deserialize)]
        struct R {
            checkpoints: Vec<Checkpoint>,
        }
        Ok(self.get::<R>(&format!("/checkpoints?limit={limit}"))?.checkpoints)
    }
    pub fn sessions(&self) -> Result<Vec<SessionRow>> {
        #[derive(serde::Deserialize)]
        struct R {
            sessions: Vec<SessionRow>,
        }
        Ok(self.get::<R>("/sessions")?.sessions)
    }
    pub fn agents(&self) -> Result<Vec<AgentConfig>> {
        #[derive(serde::Deserialize)]
        struct R {
            agents: Vec<AgentConfig>,
        }
        Ok(self.get::<R>("/agents")?.agents)
    }
    pub fn save_agents(&self, agents: &[AgentConfig]) -> Result<Ok_> {
        self.post("/agents", json!({ "agents": agents }))
    }
    pub fn set_theme(&self, theme: &str) -> Result<Value> {
        self.post("/theme", json!({ "theme": theme }))
    }
    pub fn set_auto(&self, auto: bool) -> Result<Value> {
        self.post("/auto", json!({ "auto": auto }))
    }
    pub fn set_settings(&self, patch: Value) -> Result<Value> {
        self.post("/settings", patch)
    }
    pub fn providers(&self) -> Result<Providers> {
        #[derive(serde::Deserialize)]
        struct R {
            providers: Providers,
        }
        Ok(self.get::<R>("/providers")?.providers)
    }
    pub fn models(&self, provider: &str) -> Result<Vec<String>> {
        #[derive(serde::Deserialize)]
        struct R {
            models: Vec<String>,
        }
        Ok(self.get::<R>(&format!("/models?provider={}", enc(provider)))?.models)
    }
    pub fn switch_model(&self, agent_id: &str, provider: &str, model: &str) -> Result<Value> {
        self.post("/model", json!({ "agentId": agent_id, "provider": provider, "model": model }))
    }
    pub fn reassign(&self, task_id: &str, agent_id: &str) -> Result<Value> {
        self.post("/reassign", json!({ "taskId": task_id, "agentId": agent_id }))
    }
    pub fn credentials(&self) -> Result<Vec<Credential>> {
        #[derive(serde::Deserialize)]
        struct R {
            credentials: Vec<Credential>,
        }
        Ok(self.get::<R>("/auth")?.credentials)
    }
    pub fn save_credential(&self, provider: &str, kind: &str, key: Option<&str>, base_url: Option<&str>) -> Result<Ok_> {
        let mut body = json!({ "provider": provider, "type": kind });
        if let Some(k) = key {
            body["key"] = json!(k);
        }
        if let Some(b) = base_url {
            body["baseURL"] = json!(b);
        }
        self.post("/auth", body)
    }
    pub fn remove_credential(&self, provider: &str) -> Result<Value> {
        self.req("DELETE", &format!("/auth?provider={}", enc(provider)), None, None)
    }
    pub fn worktree(&self) -> Result<WorktreeStatus> {
        self.get("/worktree")
    }
    pub fn merge_worktree(&self) -> Result<Ok_> {
        self.post("/worktree/merge", json!({}))
    }
    pub fn discard_worktree(&self) -> Result<Ok_> {
        self.post("/worktree/discard", json!({}))
    }
    pub fn files(&self) -> Result<Vec<String>> {
        #[derive(serde::Deserialize)]
        struct R {
            files: Vec<String>,
        }
        Ok(self.get::<R>("/files")?.files)
    }
    pub fn files_full(&self) -> Result<(Vec<String>, bool)> {
        #[derive(serde::Deserialize)]
        struct R {
            files: Vec<String>,
            #[serde(default)]
            truncated: bool,
        }
        let r: R = self.get("/files")?;
        Ok((r.files, r.truncated))
    }
    pub fn file(&self, path: &str) -> Result<String> {
        #[derive(serde::Deserialize)]
        struct R {
            content: String,
        }
        Ok(self.get::<R>(&format!("/file?path={}", enc(path)))?.content)
    }
    // Local models (src/local/routes.ts). The catalogue can take a while on a slow network.
    pub fn local_device(&self) -> Result<LocalDevice> {
        self.get("/local/device")
    }
    pub fn catalog(&self, q: &CatalogQuery) -> Result<CatalogResult> {
        let mut p = format!("tab={}", q.tab);
        if !q.q.is_empty() {
            p.push_str(&format!("&q={}", enc(&q.q)));
        }
        if !q.sort.is_empty() {
            p.push_str(&format!("&sort={}", q.sort));
        }
        if q.tools {
            p.push_str("&tools=1");
        }
        if q.fits {
            p.push_str("&fits=1");
        }
        if !q.size.is_empty() {
            p.push_str(&format!("&size={}", q.size));
        }
        if !q.format.is_empty() && q.format != "any" {
            p.push_str(&format!("&format={}", q.format));
        }
        self.req("GET", &format!("/local/catalog?{p}"), None, Some(Duration::from_secs(45)))
    }
    pub fn found_models(&self) -> Result<Vec<FoundModel>> {
        #[derive(serde::Deserialize)]
        struct R {
            models: Vec<FoundModel>,
        }
        Ok(self.req::<R>("GET", "/local/discover", None, Some(Duration::from_secs(45)))?.models)
    }
    pub fn add_found_model(&self, id: &str) -> Result<Value> {
        self.post("/local/import", json!({ "id": id }))
    }
    pub fn team_fit(&self, models: &[String]) -> Result<TeamFit> {
        self.post("/local/team-fit", json!({ "models": models }))
    }
    pub fn install_mlx(&self) -> Result<Value> {
        self.post("/local/engine/mlx", json!({}))
    }
    pub fn remove_mlx(&self) -> Result<Value> {
        self.req("DELETE", "/local/engine/mlx", None, None)
    }
    pub fn model_detail(&self, repo: &str) -> Result<ModelDetail> {
        self.req("GET", &format!("/local/catalog/model?repo={}", enc(repo)), None, Some(Duration::from_secs(45)))
    }
    pub fn installed_models(&self) -> Result<(Vec<InstalledModel>, Vec<DownloadProgress>)> {
        #[derive(serde::Deserialize)]
        struct R {
            #[serde(default)]
            models: Vec<InstalledModel>,
            #[serde(default)]
            downloads: Vec<DownloadProgress>,
        }
        let r: R = self.get("/local/models")?;
        Ok((r.models, r.downloads))
    }
    pub fn download(&self, repo: &str, quant: &str) -> Result<Value> {
        self.req("POST", "/local/download", Some(json!({ "repo": repo, "quant": quant })), Some(Duration::from_secs(45)))
    }
    pub fn cancel_download(&self, id: &str) -> Result<Value> {
        self.post("/local/download/cancel", json!({ "id": id }))
    }
    pub fn delete_model(&self, id: &str) -> Result<Value> {
        self.req("DELETE", &format!("/local/models?id={}", enc(id)), None, None)
    }
    pub fn unload_model(&self, model: &str) -> Result<Value> {
        self.post("/local/unload", json!({ "model": model }))
    }
    pub fn check_model(&self, id: &str) -> Result<Value> {
        self.post("/local/models/check", json!({ "id": id }))
    }
    pub fn web_search(&self) -> Result<Value> {
        self.get("/websearch")
    }
    pub fn save_web_search_key(&self, key: &str) -> Result<Value> {
        self.req("POST", "/websearch", Some(json!({ "key": key })), Some(Duration::from_secs(45)))
    }
    pub fn remove_web_search_key(&self) -> Result<Value> {
        self.req("DELETE", "/websearch", None, None)
    }
    /// `scope`: "agent" (always allow for this agent) or "path"; `edited`: the input as changed.
    pub fn approve(&self, ok: bool, scope: Option<&str>, edited: Option<Value>, id: Option<i64>) -> Result<Value> {
        let mut body = json!({ "ok": ok });
        if let Some(s) = scope {
            body["scope"] = json!(s);
        }
        if let Some(e) = edited {
            body["edited"] = e;
        }
        if let Some(i) = id {
            body["id"] = json!(i);
        }
        self.post("/approval", body)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn encodes_query_values() {
        assert_eq!(super::enc("a b/c"), "a%20b%2Fc");
    }
}
