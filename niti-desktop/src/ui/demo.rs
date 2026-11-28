//! Demo mode (`NITI_DESKTOP_DEMO=1`, run by scripts/demo.ts): the app filled with a convincing
//! session for promotional pictures and recordings — six agents mid-way through shipping a
//! feature, with transcripts, diffs, shell output, a plan with dependencies, agents messaging each
//! other, a year of token history and a catalogue of local models. It's all placeholder data put
//! straight into the app's state; nothing reaches a model and the project is a throwaway one.
//!
//! `fill` lays the scene once; `tick` keeps it moving (tools finishing, replies streaming, tokens
//! rolling, messages pulsing across the graph) so a recording looks like real work.

use std::collections::HashMap;

use gpui::Context;

use super::workspace::Workspace;
use crate::core::types::*;
use crate::state::humanize::NoteTone;
use crate::state::reducer::{AgentStatus, FeedItem, FeedKind, FeedTone, Item, ItemKind, Run, ToolStatus, Touch};

pub const GOAL: &str = "Ship usage-based billing for the public API";

/// The six teammates: id (as in the fixture's agents.yaml), role, provider, model.
const TEAM: [(&str, &str, &str, &str); 6] = [
    ("architect", "Architect", "local", "qwen3-coder-30b-a3b"),
    ("backend", "Backend", "local", "devstral-small-2507"),
    ("frontend", "Frontend", "local", "gemma-3-27b-it"),
    ("tester", "Tester", "local", "gpt-oss-20b"),
    ("reviewer", "Reviewer", "local", "deepseek-r1-distill-qwen-14b"),
    ("devops", "DevOps", "local", "llama-4-scout-17b"),
];

pub fn team_ids() -> Vec<&'static str> {
    TEAM.iter().map(|t| t.0).collect()
}

/// A tiny deterministic generator, so every run of the demo looks the same.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % 1_000_000) as f64 / 1_000_000.0
    }
}

fn hunk(lines: &[(&str, &str)], start: i64) -> Hunk {
    let mut o = start;
    let mut n = start;
    Hunk {
        lines: lines
            .iter()
            .map(|(k, t)| {
                let l = HunkLine { k: k.to_string(), t: t.to_string(), o: (*k != "+").then_some(o), n: (*k != "-").then_some(n) };
                if *k != "+" {
                    o += 1;
                }
                if *k != "-" {
                    n += 1;
                }
                l
            })
            .collect(),
    }
}

struct Script {
    id: u64,
    now: i64,
    items: Vec<Item>,
}
impl Script {
    fn push(&mut self, kind: ItemKind) {
        self.id += 1;
        self.now += 4_000;
        self.items.push(Item { id: self.id, time: self.now, kind });
    }
    fn step(&mut self, t: &str) {
        self.push(ItemKind::Note { tone: NoteTone::Step, text: t.into(), key_error: false });
    }
    fn thought(&mut self, t: &str) {
        self.push(ItemKind::Note { tone: NoteTone::Thought, text: t.into(), key_error: false });
    }
    fn tool(&mut self, verb: &str, target: &str, ms: i64, outcome: &str) {
        let at = self.now;
        self.push(ItemKind::Tool { call_id: None, tool: verb.to_lowercase(), verb: verb.into(), target: target.into(), status: ToolStatus::Ok, started_at: at, duration_ms: Some(ms), live: None, outcome: (!outcome.is_empty()).then(|| outcome.to_string()), error: None });
    }
    fn running(&mut self, verb: &str, target: &str) {
        let at = self.now;
        self.push(ItemKind::Tool { call_id: None, tool: verb.to_lowercase(), verb: verb.into(), target: target.into(), status: ToolStatus::Running, started_at: at, duration_ms: None, live: None, outcome: None, error: None });
    }
    fn diff(&mut self, path: &str, created: bool, lines: &[(&str, &str)], start: i64) {
        let added = lines.iter().filter(|l| l.0 == "+").count() as i64;
        let removed = lines.iter().filter(|l| l.0 == "-").count() as i64;
        self.push(ItemKind::Diff { call_id: None, path: path.into(), created, added, removed, hunks: vec![hunk(lines, start)], more: 0, duration_ms: Some(900) });
    }
    fn shell(&mut self, cmd: &str, ok: bool, body: &[&str], outcome: &str) {
        self.push(ItemKind::Shell { call_id: None, command: cmd.into(), ok, duration_ms: 3_400, outcome: Some(outcome.into()), body: body.iter().map(|s| s.to_string()).collect(), lines: body.len() as i64, exit_code: Some(if ok { 0 } else { 1 }) });
    }
    fn text(&mut self, t: &str, streaming: bool) {
        self.push(ItemKind::Text { text: t.into(), streaming });
    }
}

fn transcript(id: &str, start: i64) -> Vec<Item> {
    let mut s = Script { id: start as u64, now: start, items: Vec::new() };
    match id {
        "architect" => {
            s.step("Plan: usage-based billing for the public API");
            s.thought("Metering has to sit on the request path but never slow it: count in memory, flush to Postgres every few seconds, reconcile nightly against Stripe.");
            s.tool("Read", "src/api/router.ts", 120, "212 lines");
            s.tool("Search", "rateLimit", 340, "9 hits");
            s.tool("Read", "src/db/schema.ts", 90, "388 lines");
            s.text("I split this into 14 tasks across the team. Backend owns metering and the Stripe sync, Frontend the usage page, Tester the contract tests, DevOps the migration and the nightly job, Reviewer gates every merge.", false);
            s.tool("Plan", "14 tasks", 60, "");
            s.step("t9: reconcile metered usage with Stripe invoices");
            s.tool("Read", "src/billing/reconcile.ts", 110, "");
            s.text("The reconciler should tolerate Stripe's eventual consistency: compare per-day buckets, and only flag drift above 0.5%.", true);
        }
        "backend" => {
            s.step("t2: record usage on every API request");
            s.tool("Read", "src/api/middleware/auth.ts", 80, "96 lines");
            s.diff("src/billing/meter.ts", true, &[("+", "export class Meter {"), ("+", "  private counts = new Map<string, number>();"), ("+", "  record(key: string, units = 1) {"), ("+", "    this.counts.set(key, (this.counts.get(key) ?? 0) + units);"), ("+", "  }"), ("+", "  async flush(db: Db) {"), ("+", "    const rows = [...this.counts].map(([key, n]) => ({ key, n, at: now() }));"), ("+", "    this.counts.clear();"), ("+", "    await db.insert(usageEvents).values(rows);"), ("+", "  }"), ("+", "}")], 1);
            s.diff("src/api/middleware/meter.ts", true, &[("+", "export const meter = (m: Meter): Middleware => async (req, next) => {"), ("+", "  const res = await next(req);"), ("+", "  if (res.ok) m.record(req.apiKey.id, req.route.cost);"), ("+", "  return res;"), ("+", "};")], 1);
            s.shell("bun test src/billing", true, &["✓ meter › counts per key (2ms)", "✓ meter › flushes in one insert (5ms)", "✓ meter › survives a failed flush (3ms)", "", " 3 pass", " 0 fail"], "3 passed");
            s.step("t5: sync metered usage to Stripe");
            s.tool("Read", "src/billing/stripe.ts", 140, "180 lines");
            s.diff("src/billing/stripe.ts", false, &[(" ", "export async function reportUsage(sub: Subscription, n: number) {"), ("-", "  await stripe.subscriptionItems.createUsageRecord(sub.item, { quantity: n });"), ("+", "  await stripe.subscriptionItems.createUsageRecord(sub.item, {"), ("+", "    quantity: n,"), ("+", "    timestamp: 'now',"), ("+", "    action: 'increment',"), ("+", "  }, { idempotencyKey: `${sub.id}:${bucket()}` });"), (" ", "}")], 41);
            s.running("Run", "bun test src/billing/stripe.test.ts");
        }
        "frontend" => {
            s.step("t6: usage page in the dashboard");
            s.tool("Read", "web/src/pages/billing.tsx", 90, "140 lines");
            s.tool("Find", "web/src/components/chart", 40, "6 files");
            s.diff("web/src/pages/usage.tsx", true, &[("+", "export function UsagePage() {"), ("+", "  const { data } = useUsage({ days: 30 });"), ("+", "  return ("), ("+", "    <Page title=\"Usage\">"), ("+", "      <StatRow items={data.totals} />"), ("+", "      <UsageChart series={data.daily} />"), ("+", "      <TopKeys rows={data.byKey} />"), ("+", "    </Page>"), ("+", "  );"), ("+", "}")], 1);
            s.text("The usage page is in. It reads the new /v1/usage endpoint and shows the last 30 days per API key, with the current invoice's running total on top.", false);
            s.step("t10: usage alerts at 80% and 100% of plan");
            s.running("Edit", "web/src/components/usage-alert.tsx");
        }
        "tester" => {
            s.step("t7: contract tests for /v1/usage");
            s.diff("tests/usage.contract.test.ts", true, &[("+", "test('usage is counted once per successful call', async () => {"), ("+", "  await api.get('/v1/projects', { key });"), ("+", "  await meter.flush(db);"), ("+", "  expect(await usageFor(key)).toBe(1);"), ("+", "});")], 1);
            s.shell("bun test tests/usage.contract.test.ts", false, &["✓ counts a successful call", "✗ does not count a 429", "  expected 0, received 1", "", " 1 pass", " 1 fail"], "1 failed");
            s.text("A rate-limited request still gets metered. I've sent it to Backend: the meter runs after the limiter, so it needs to skip non-2xx responses.", false);
            s.step("t8: load test the metering path");
            s.running("Run", "k6 run load/usage.js");
        }
        "reviewer" => {
            s.step("Review: t2 metering middleware");
            s.tool("Read", "src/api/middleware/meter.ts", 70, "");
            s.tool("Read", "src/billing/meter.ts", 80, "");
            s.text("Looks right. One change: flush on SIGTERM too, or a deploy drops up to five seconds of usage. Approved once that's in.", false);
            s.step("Review: t6 usage page");
            s.tool("Read", "web/src/pages/usage.tsx", 60, "");
            s.text("Approved. Nice touch on the empty state.", false);
        }
        _ => {
            s.step("t3: migration for usage_events");
            s.diff("db/migrations/0042_usage_events.sql", true, &[("+", "CREATE TABLE usage_events ("), ("+", "  key_id   uuid NOT NULL REFERENCES api_keys(id),"), ("+", "  n        integer NOT NULL,"), ("+", "  at       timestamptz NOT NULL DEFAULT now()"), ("+", ");"), ("+", "CREATE INDEX usage_events_key_at ON usage_events (key_id, at);")], 1);
            s.shell("bun run db:migrate", true, &["applying 0042_usage_events.sql … done (84 ms)", "1 migration applied"], "applied");
            s.step("t11: nightly reconcile job");
            s.diff(".github/workflows/reconcile.yml", true, &[("+", "on:"), ("+", "  schedule: [{ cron: '15 3 * * *' }]"), ("+", "jobs:"), ("+", "  reconcile:"), ("+", "    runs-on: ubuntu-latest"), ("+", "    steps:"), ("+", "      - run: bun run billing:reconcile")], 1);
            s.text("Migration applied on staging and the nightly job is scheduled for 03:15 UTC.", false);
        }
    }
    s.items
}

fn task(id: &str, desc: &str, who: &str, status: TaskStatus, deps: &[&str]) -> crate::core::types::Task {
    crate::core::types::Task { id: id.into(), description: desc.into(), assigned_to: Some(who.into()), status, role: Some(who.into()), depends_on: (!deps.is_empty()).then(|| deps.iter().map(|d| d.to_string()).collect()), ..Default::default() }
}

fn message(i: usize, from: &str, to: &str, kind: &str, subject: &str, time: i64) -> AgentMessage {
    AgentMessage { id: format!("m{i}"), from: from.into(), to: to.into(), kind: kind.into(), subject: subject.into(), body: subject.into(), refs: None, time }
}

/// Lays the whole scene: agents, transcripts, tasks, messages, usage, history, models.
pub fn fill(w: &mut Workspace, cx: &mut Context<Workspace>) {
    let now = now_ms();
    let start = now - 26 * 60_000;
    let mut rng = Rng(0x9e3779b97f4a7c15);
    let s = &mut w.s;
    s.goal = GOAL.into();
    s.active = true;
    s.run_started_at = start;
    s.status = "6 agents working".into();
    s.cost_known = true;

    // The agents: real ids from the team, placeholder models, statuses, usage, transcripts.
    let statuses = [AgentStatus::Working, AgentStatus::Working, AgentStatus::Working, AgentStatus::Working, AgentStatus::Done, AgentStatus::Done];
    let activity = ["Reconciling with Stripe", "Running stripe.test.ts", "Editing usage-alert.tsx", "Load testing /v1/usage", "", ""];
    let mut tin = 0.0;
    let mut tout = 0.0;
    for (k, (id, role, provider, model)) in TEAM.iter().enumerate() {
        let Some(a) = s.agents.get_mut(*id) else { continue };
        a.cfg.role = role.to_string();
        a.cfg.provider = provider.to_string();
        a.cfg.model = model.to_string();
        a.status = statuses[k];
        a.activity = activity[k].into();
        let input = 180_000.0 + rng.next() * 640_000.0;
        let output = input * (0.08 + rng.next() * 0.1);
        a.usage = AgentUsage { input_tokens: input, output_tokens: output, calls: 40.0 + (rng.next() * 140.0).round(), last_input: 18_000.0 + rng.next() * 76_000.0, cache_read_tokens: input * 0.4, cache_write_tokens: 0.0, reasoning_tokens: output * 0.3 };
        a.ctx_limit = 128_000.0;
        a.items = transcript(id, start + k as i64 * 1_000);
        // What's still running started a moment ago, not when the scene began.
        for (j, it) in a.items.iter_mut().enumerate() {
            if let ItemKind::Tool { status: ToolStatus::Running, started_at, .. } = &mut it.kind {
                *started_at = now - 2_000 - j as i64 * 300;
            }
        }
        a.last_active = now;
        a.todos = (k == 1).then(|| {
            vec![
                Todo { text: "Meter successful calls".into(), status: "done".into() },
                Todo { text: "Idempotent Stripe usage records".into(), status: "doing".into() },
                Todo { text: "Skip non-2xx responses".into(), status: "pending".into() },
            ]
        });
        a.rev += 1;
        tin += input;
        tout += output;
    }
    s.lead_id = Some("architect".into());
    s.totals = Totals { input_tokens: tin, output_tokens: tout, calls: 612.0, cache_read_tokens: tin * 0.4, cache_write_tokens: 0.0 };
    s.cost = 4.86;

    // The plan: 14 tasks, a real dependency graph, mid-way.
    use TaskStatus::*;
    s.tasks = vec![
        task("t1", "Design the metering model and the billing schema", "architect", Done, &[]),
        task("t2", "Record usage on every successful API request", "backend", Done, &["t1"]),
        task("t3", "Migration for the usage_events table", "devops", Done, &["t1"]),
        task("t4", "GET /v1/usage endpoint with per-key totals", "backend", Done, &["t2", "t3"]),
        task("t5", "Sync metered usage to Stripe, idempotently", "backend", InProgress, &["t4"]),
        task("t6", "Usage page in the dashboard", "frontend", Done, &["t4"]),
        task("t7", "Contract tests for /v1/usage", "tester", Failed, &["t4"]),
        task("t8", "Load test the metering path at 5k rps", "tester", InProgress, &["t2"]),
        task("t9", "Reconcile metered usage with Stripe invoices", "architect", InProgress, &["t5"]),
        task("t10", "Usage alerts at 80% and 100% of plan", "frontend", InProgress, &["t6"]),
        task("t11", "Nightly reconcile job", "devops", Done, &["t3"]),
        task("t12", "Review: metering middleware", "reviewer", Done, &["t2"]),
        task("t13", "Review: Stripe sync", "reviewer", Pending, &["t5"]),
        task("t14", "Docs: billing and usage for API customers", "frontend", Pending, &["t9", "t10"]),
    ];

    // The team talking: hand-offs, questions, reviews — the graph's edges and pulses.
    let talk = [
        ("architect", "*", "broadcast", "Plan is up: 14 tasks, metering first"),
        ("architect", "backend", "handoff", "t2: meter successful calls in middleware"),
        ("architect", "devops", "handoff", "t3: usage_events migration"),
        ("devops", "backend", "artifact", "usage_events is on staging"),
        ("backend", "reviewer", "review", "t2 ready for review"),
        ("reviewer", "backend", "review", "Flush on SIGTERM, then approved"),
        ("backend", "frontend", "handoff", "/v1/usage is live on staging"),
        ("frontend", "reviewer", "review", "Usage page ready"),
        ("reviewer", "frontend", "answer", "Approved — nice empty state"),
        ("backend", "tester", "handoff", "Contract tests for /v1/usage"),
        ("tester", "backend", "question", "A 429 still gets metered — intended?"),
        ("backend", "tester", "answer", "No — skipping non-2xx now"),
        ("architect", "backend", "handoff", "t5: Stripe sync, idempotent"),
        ("tester", "devops", "question", "Can I get a k6 runner on staging?"),
        ("devops", "tester", "answer", "Runner up: load-1.staging"),
        ("frontend", "architect", "question", "Alert thresholds per plan or global?"),
        ("architect", "frontend", "answer", "Per plan, 80% and 100%"),
        ("backend", "architect", "artifact", "Stripe usage records are idempotent"),
    ];
    s.messages = talk.iter().enumerate().map(|(i, (f, t, k, subj))| message(i, f, t, k, subj, start + i as i64 * 75_000)).collect();
    s.feed = s.messages.iter().enumerate().map(|(i, m)| FeedItem { id: i as u64 + 1, time: m.time, kind: FeedKind::Message(m.clone()) }).collect();
    s.feed.insert(0, FeedItem { id: 1000, time: start, kind: FeedKind::Event { text: "Planned 14 tasks for 6 agents".into(), tone: FeedTone::Info } });

    // Files the run touched.
    let touched = [
        ("src/billing/meter.ts", Touch::Added),
        ("src/api/middleware/meter.ts", Touch::Added),
        ("src/billing/stripe.ts", Touch::Modified),
        ("src/billing/reconcile.ts", Touch::Modified),
        ("src/api/router.ts", Touch::Modified),
        ("src/api/routes/usage.ts", Touch::Added),
        ("web/src/pages/usage.tsx", Touch::Added),
        ("web/src/components/usage-alert.tsx", Touch::Added),
        ("tests/usage.contract.test.ts", Touch::Added),
        ("db/migrations/0042_usage_events.sql", Touch::Added),
        (".github/workflows/reconcile.yml", Touch::Added),
        ("load/usage.js", Touch::Added),
    ];
    s.touched = touched.iter().map(|(p, k)| (p.to_string(), *k)).collect::<HashMap<_, _>>();

    // Earlier runs, for the Tokens page's table.
    let past = [("Add API keys with scopes", 1_920_000, 412_000.0, 1.74), ("Rate limit the public API per key", 1_210_000, 288_000.0, 1.12), ("Move sessions to Redis", 2_640_000, 530_000.0, 2.31), ("Fix flaky webhook retries", 640_000, 96_000.0, 0.38), ("Postgres connection pooling", 980_000, 170_000.0, 0.66)];
    s.runs = past
        .iter()
        .enumerate()
        .map(|(i, (g, ms, tok, usd))| Run { summary: TurnSummary { goal: g.to_string(), ok: i != 3, cancelled: false, summary: String::new(), next: vec![], files: vec![], duration_ms: *ms, tokens: *tok, cost: *usd, cost_known: true }, at: now - (i as i64 + 1) * 3 * 3_600_000 })
        .collect();
    s.rate_limits = vec![RateLimitSnapshot { provider: "local · llama.cpp".into(), remaining_tokens: None, remaining_requests: Some(1000.0) }];

    // A year of history for the heatmap and the 90-day chart: busier on weekdays, growing.
    let today = crate::state::stats::today();
    let mut per_day = Vec::new();
    for d in (today - 364)..=today {
        let wd = crate::state::stats::weekday(d);
        let age = (today - d) as f64 / 364.0;
        let busy = if wd >= 5 { 0.25 } else { 1.0 };
        let r = rng.next();
        if r < 0.12 + age * 0.25 {
            continue;
        }
        let tokens = (40_000.0 + rng.next() * 900_000.0) * busy * (1.4 - age);
        per_day.push(DayStat { date: crate::state::stats::key(d), tokens, msgs: (tokens / 2_400.0).round() });
    }
    let total: f64 = per_day.iter().map(|d| d.tokens).sum();
    let models = [("qwen3-coder-30b-a3b", 0.34), ("devstral-small-2507", 0.22), ("gemma-3-27b-it", 0.16), ("gpt-oss-20b", 0.12), ("deepseek-r1-distill-qwen-14b", 0.1), ("llama-4-scout-17b", 0.06)];
    let stats = Stats {
        per_model: models.iter().map(|(n, share)| ModelStat { name: format!("local/{n}"), in_tokens: total * share * 0.88, out_tokens: total * share * 0.12, msgs: (total * share / 2_400.0).round(), usd: 0.0, priced: true }).collect(),
        per_day,
        sessions: 214.0,
        in_tokens: total * 0.88,
        out_tokens: total * 0.12,
        longest_session_ms: 7_820_000.0,
        total_usd: 0.0,
        cost_complete: true,
    };
    w.tok.stats = Some(Ok(stats));

    // A catalogue of local models, with their families' marks.
    super::models::demo_catalog(w, catalog(), cx);
    cx.notify();
}

/// Puts the demo catalogue back: the engine's own (the fixture's one model) can land after it.
pub fn catalog_again(w: &mut Workspace, cx: &mut Context<Workspace>) {
    super::models::demo_catalog(w, catalog(), cx);
}

fn catalog() -> CatalogResult {
    let m = |repo: &str, name: &str, params: f64, ctx: f64, dl: f64, likes: f64, quant: &str, size: f64, tier: &str, thinking: bool, installed: bool| CatalogModel {
        repo: repo.into(),
        format: "gguf".into(),
        name: name.into(),
        author: repo.split('/').next().unwrap_or("").into(),
        downloads: dl,
        likes,
        last_modified: Some("2026-11-02T10:00:00Z".into()),
        license: Some("apache-2.0".into()),
        gated: false,
        params: Some(params),
        architecture: None,
        context_length: Some(ctx),
        tools: true,
        thinking,
        quants: vec![QuantFile { quant: quant.into(), files: vec![], bpw: 4.8, size: Some(size), estimated: None }],
        pick: Some(Pick { quant: quant.into(), fit: Fit { tier: tier.into(), need: size * 1.2, budget: 11.5e9, ctx: 32_768.0 } }),
        installed: if installed { vec![quant.into()] } else { vec![] },
    };
    CatalogResult {
        models: vec![
            m("unsloth/Qwen3-Coder-30B-A3B-Instruct-GGUF", "Qwen3-Coder-30B-A3B", 30.5e9, 262_144.0, 4.1e6, 1_840.0, "Q4_K_M", 9.4e9, "tight", false, true),
            m("mistralai/Devstral-Small-2507-GGUF", "Devstral-Small-2507", 23.6e9, 131_072.0, 2.7e6, 1_120.0, "Q4_K_M", 7.9e9, "runs-well", false, true),
            m("lmstudio-community/gemma-3-27b-it-GGUF", "Gemma-3-27B-it", 27.4e9, 131_072.0, 3.3e6, 2_210.0, "Q4_K_M", 9.1e9, "tight", false, false),
            m("ggml-org/gpt-oss-20b-GGUF", "gpt-oss-20b", 20.9e9, 131_072.0, 5.6e6, 3_480.0, "MXFP4", 6.8e9, "runs-well", true, true),
            m("bartowski/DeepSeek-R1-Distill-Qwen-14B-GGUF", "DeepSeek-R1-Distill-Qwen-14B", 14.8e9, 131_072.0, 1.9e6, 960.0, "Q5_K_M", 5.2e9, "runs-well", true, false),
            m("unsloth/Llama-4-Scout-17B-16E-Instruct-GGUF", "Llama-4-Scout-17B", 108e9, 1_048_576.0, 1.4e6, 870.0, "IQ2_XXS", 31.0e9, "wont-fit", false, false),
            m("unsloth/Qwen3-8B-GGUF", "Qwen3-8B", 8.2e9, 131_072.0, 6.8e6, 2_940.0, "Q6_K", 3.6e9, "runs-well", true, false),
            m("microsoft/Phi-4-mini-instruct-GGUF", "Phi-4-mini", 3.8e9, 131_072.0, 1.2e6, 640.0, "Q8_0", 2.1e9, "runs-well", false, false),
            m("ibm-granite/granite-4.0-h-small-GGUF", "Granite-4.0-H-Small", 32.2e9, 131_072.0, 0.8e6, 410.0, "Q4_K_M", 10.2e9, "tight", false, false),
            m("LiquidAI/LFM2-8B-A1B-GGUF", "LFM2-8B-A1B", 8.3e9, 32_768.0, 0.6e6, 380.0, "Q4_K_M", 2.9e9, "runs-well", false, false),
            m("nvidia/NVIDIA-Nemotron-Nano-9B-v2-GGUF", "Nemotron-Nano-9B-v2", 8.9e9, 131_072.0, 0.9e6, 520.0, "Q4_K_M", 3.4e9, "runs-well", true, false),
            m("zai-org/GLM-4.5-Air-GGUF", "GLM-4.5-Air", 106e9, 131_072.0, 1.1e6, 1_330.0, "IQ2_M", 34.0e9, "wont-fit", true, false),
            m("moonshotai/Kimi-Dev-72B-GGUF", "Kimi-Dev-72B", 72.7e9, 131_072.0, 0.4e6, 290.0, "IQ2_XS", 22.0e9, "wont-fit", false, false),
            m("allenai/OLMo-2-1124-13B-Instruct-GGUF", "OLMo-2-13B", 13.7e9, 4_096.0, 0.3e6, 210.0, "Q5_K_M", 4.9e9, "runs-well", false, false),
        ],
        offline: Some(false),
        error: None,
    }
}

/// One beat of the live scene (every ~700ms while recording): a running tool finishes and the
/// next starts, the lead's reply streams on, tokens roll up, now and then a message crosses
/// the graph and a task moves.
pub fn tick(w: &mut Workspace, beat: u64, cx: &mut Context<Workspace>) {
    let now = now_ms();
    let mut rng = Rng(0x1234_5678 ^ beat.wrapping_mul(2654435761));
    let s = &mut w.s;
    let working: Vec<String> = s.order.iter().filter(|id| s.agents.get(*id).is_some_and(|a| a.status == AgentStatus::Working)).cloned().collect();
    if working.is_empty() {
        return;
    }
    let id = working[(beat as usize) % working.len()].clone();
    let next_id = s.next_id + 10_000 + beat;
    if let Some(a) = s.agents.get_mut(&id) {
        a.usage.input_tokens += 1_800.0 + rng.next() * 6_000.0;
        a.usage.output_tokens += 200.0 + rng.next() * 900.0;
        a.usage.last_input = (a.usage.last_input + 900.0).min(a.ctx_limit * 0.92);
        match a.items.last_mut().map(|i| &mut i.kind) {
            Some(ItemKind::Text { text, streaming }) if *streaming => {
                const MORE: [&str; 6] = [" Buckets are keyed by", " API key and UTC day,", " so a late Stripe event", " lands in the right one.", " Drift above 0.5% opens", " a task for Backend."];
                text.push_str(MORE[(beat as usize) % MORE.len()]);
                if text.len() > 420 {
                    *streaming = false;
                }
            }
            Some(ItemKind::Tool { status, duration_ms, started_at, outcome, .. }) if *status == ToolStatus::Running && beat.is_multiple_of(2) => {
                *status = ToolStatus::Ok;
                *duration_ms = Some((now - *started_at).clamp(800, 9_000));
                *outcome = Some("done".into());
            }
            _ => {
                const NEXT: [(&str, &str); 6] = [("Read", "src/billing/invoice.ts"), ("Search", "usage_events"), ("Edit", "src/billing/reconcile.ts"), ("Run", "bun test src/billing"), ("Read", "web/src/hooks/use-usage.ts"), ("Find", "tests/**/*.contract.test.ts")];
                let (verb, target) = NEXT[(beat as usize / 3) % NEXT.len()];
                a.items.push(Item { id: next_id, time: now, kind: ItemKind::Tool { call_id: None, tool: verb.to_lowercase(), verb: verb.into(), target: target.into(), status: ToolStatus::Running, started_at: now, duration_ms: None, live: None, outcome: None, error: None } });
                a.activity = format!("{verb} {target}");
            }
        }
        a.rev += 1;
    }
    s.totals.input_tokens = s.agents.values().map(|a| a.usage.input_tokens).sum();
    s.totals.output_tokens = s.agents.values().map(|a| a.usage.output_tokens).sum();
    s.totals.calls += 1.0;
    s.cost += 0.004;
    if beat.is_multiple_of(5) {
        let pairs = [("backend", "reviewer", "review", "Stripe sync ready for review"), ("tester", "backend", "question", "Retry budget for Stripe 5xx?"), ("architect", "frontend", "handoff", "t14: customer-facing docs"), ("devops", "architect", "artifact", "Reconcile job dry-run: 0.2% drift"), ("reviewer", "backend", "review", "Approved with one nit")];
        let (f, t, k, subj) = pairs[(beat as usize / 5) % pairs.len()];
        let m = message(1000 + beat as usize, f, t, k, subj, now);
        s.feed.push(FeedItem { id: 5000 + beat, time: now, kind: FeedKind::Message(m.clone()) });
        s.messages.push(m);
    }
    cx.notify();
}
