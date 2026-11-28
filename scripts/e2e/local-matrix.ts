// The local-models matrix: a real niti core runs the coffee-shop goal with teams of models from the
// fake zoo (fakezoo.ts) — every kind of lead against every kind of worker, on both engines, and teams
// of every shape (one agent to six; all on one model, five and one, three and two, three pairs, six
// different; a chat-only or bad-planning lead; both engines in one team) — and each run is held to
// what "works" means for local models:
//   1. a plan with work for the server's and the pages' builders, published before any task starts;
//   2. every task done and the project passing niti's acceptance checks — or, where nobody can
//      build, a reply that says so (never a silent "done");
//   3. no prose dumps, template tokens or thinking in the chat;
//   4. chat-only models never get a task;
//   5. two models that don't fit in memory together are never loaded at once;
//   6. a team whose models take turns runs one task at a time (none stops halfway for a swap);
//   7. no file is written by two agents at once.
// No network, no model, no cost. Default: each persona leads once and works once, per engine, plus
// every team shape. --full: every lead × every worker (450) and the shapes. --only=<lead>,<worker>
// runs one pair, --team=<shape> one shape, --team=all the shapes alone.
//   bun scripts/e2e/local-matrix.ts [--full] [--only=fence,lazy] [--team=5+1] [--engine=gguf|mlx] [--jobs=4]
import { mkdtempSync, mkdirSync, writeFileSync, existsSync, readFileSync, realpathSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { PERSONAS, installZoo as install, zooModel as modelId, type Persona } from "./fakezoo.ts";

const NITI = join(import.meta.dir, "../..");
const HERE = import.meta.dir;
const GB = 1024 ** 3;
const GOAL = "make me a stunning coffee shop landing page for Bean There, end-to-end deployment ready";
const arg = (k: string) => process.argv.find((a) => a.startsWith(`--${k}=`))?.split("=")[1];
const full = process.argv.includes("--full");
const jobs = Number(arg("jobs") ?? 4);
const engines = (arg("engine") ? [arg("engine")] : ["gguf", "mlx"]) as ("gguf" | "mlx")[];

type Engine = "gguf" | "mlx";
type Member = { persona: Persona; engine: Engine };
type Scenario = { name: string; team: Member[] }; // team[0] leads
// Teammates in the order a team grows: two UI-ish roles and two that ship it, as people build teams.
const ROLES: [string, string, string][] = [
  ["backend", "Backend", "You build the server side."],
  ["frontend", "Frontend", "You build the pages and their look."],
  ["tester", "Tester", "You write and run the tests."],
  ["docs", "Docs", "You write the README and docs."],
  ["designer", "Designer", "You design the look: palette, type and layout."],
  ["devops", "DevOps", "You make it deployable."],
];
const of = (n: number, persona: Persona, engine: Engine = "gguf"): Member[] => Array.from({ length: n }, () => ({ persona, engine }));
const SHAPES: Record<string, Member[]> = {
  solo: of(1, "native"),
  "same×3": of(3, "native"),
  "same×6": of(6, "native"),
  "same×6 mlx": of(6, "native", "mlx"),
  "5+1": [...of(5, "native"), ...of(1, "jsonline")],
  "1+5": [...of(1, "jsonline"), ...of(5, "native")],
  "3+2": [...of(3, "native"), ...of(2, "qwen3xml")],
  "2+2+2": [...of(2, "native"), ...of(2, "jsonline"), ...of(2, "fence")],
  "6 different": (["native", "jsonline", "qwen3xml", "fence", "lazy", "todo"] as Persona[]).map((p) => ({ persona: p, engine: "gguf" as Engine })),
  "chat-only lead ×4": [...of(1, "chatty"), ...of(3, "native")],
  "bad planner ×6": [...of(1, "badplanner"), ...of(5, "native")],
  "both engines": [{ persona: "native", engine: "gguf" }, { persona: "native", engine: "mlx" }, { persona: "jsonline", engine: "gguf" }],
  "rough ×4": [...of(1, "native"), ...of(1, "wanderer"), ...of(1, "overreach"), ...of(1, "needsforce", "mlx")],
};

const pairs: [Persona, Persona][] = arg("only")
  ? [arg("only")!.split(",") as [Persona, Persona]]
  : arg("team")
    ? []
    : full
      ? PERSONAS.flatMap((l) => PERSONAS.map((w) => [l, w] as [Persona, Persona]))
      : [...PERSONAS.map((p, i) => [p, PERSONAS[(i + 3) % PERSONAS.length]!] as [Persona, Persona]), ["chatty", "chatty"]];
const shapes = arg("only") ? [] : Object.entries(SHAPES).filter(([name]) => !arg("team") || arg("team") === "all" || name === arg("team"));
const scenarios: Scenario[] = [
  ...engines.flatMap((engine) => pairs.map(([lead, worker]) => ({ name: `${engine.padEnd(4)} lead=${lead.padEnd(10)} worker=${worker}`, team: [{ persona: lead, engine }, { persona: worker, engine }] }))),
  ...shapes.map(([name, team]) => ({ name: `team ${name}`, team })),
];

async function run(s: Scenario): Promise<{ s: Scenario; fails: string[]; dir: string }> {
  const P = realpathSync(mkdtempSync(join(tmpdir(), "niti-matrix-")));
  const state = realpathSync(mkdtempSync(join(tmpdir(), "niti-matrix-state-")));
  const models = join(state, "local-models");
  const ids = s.team.map((m) => modelId(m.persona, m.engine));
  s.team.forEach((m, i) => ids.indexOf(ids[i]!) === i && install(models, m.persona, m.engine));
  mkdirSync(join(P, ".niti"));
  const tools = "[read_file, write_file, edit, shell, grep, glob]";
  writeFileSync(
    join(P, ".niti/agents.yaml"),
    `agents:\n` +
      s.team.map((m, i) => `  - id: ${ROLES[i]![0]}\n    provider: local\n    model: ${ids[i]}\n    role: ${ROLES[i]![1]}\n    systemPrompt: ${JSON.stringify(ROLES[i]![2])}\n${i === 0 ? "    lead: true\n" : ""}    allowedTools: ${tools}\n`).join("") +
      `verify: false\n`,
  );
  const env = {
    ...process.env,
    NITI_TRUST: "1",
    NITI_OFFLINE: "1",
    NITI_AUTH_FILE: join(state, "auth.json"),
    NITI_TRUST_FILE: join(state, "trust.json"),
    NITI_REMOTE_FILE: join(state, "remote.json"),
    NITI_MODELS_FILE: join(state, "models.json"),
    NITI_VERSION_FILE: join(state, "version.json"),
    NITI_LOCAL_MODELS_DIR: models,
    NITI_DISCOVER_DIRS: join(state, "found"),
    NITI_MLX_ENGINE_DIR: join(state, "mlx-engine"),
    NITI_LLAMA_SERVER: join(HERE, "fakellama.ts"),
    NITI_MLX_SERVER: join(HERE, "fakemlx.ts"),
    NITI_HF_URL: "http://127.0.0.1:9",
    // A Mac where two 6 GB models don't fit together; models give way quickly.
    NITI_GPU_BUDGET: String(10 * GB),
    NITI_LOCAL_SWAP_GRACE_MS: "300",
  };
  const core = Bun.spawn(["bun", "run", join(NITI, "src/cli.ts"), "serve"], { cwd: P, env, stdout: "pipe", stderr: Bun.file(join(state, "core.log")) });
  const fails: string[] = [];
  const fail = (m: string) => fails.push(m);
  try {
    const reader = core.stdout.getReader();
    let first = "";
    while (!first.includes("\n")) first += new TextDecoder().decode((await reader.read()).value);
    const hs = JSON.parse(first.split("\n")[0]!).nitiServer as { url: string; token: string };
    const H = { authorization: `Bearer ${hs.token}`, "content-type": "application/json" };
    const post = (p: string, body: unknown = {}) => fetch(hs.url + p, { method: "POST", headers: H, body: JSON.stringify(body) });
    const events: any[] = [];
    void (async () => {
      const res = await fetch(hs.url + "/events", { headers: H });
      const rd = res.body!.getReader();
      let buf = "";
      for (;;) {
        const { value, done } = await rd.read();
        if (done) return;
        buf += new TextDecoder().decode(value);
        let i;
        while ((i = buf.indexOf("\n\n")) >= 0) {
          const line = buf.slice(0, i).split("\n").find((l) => l.startsWith("data: "));
          buf = buf.slice(i + 2);
          if (!line) continue;
          const e = JSON.parse(line.slice(6));
          events.push(e);
          if (e.kind === "approval_request" && e.requests?.length) await post("/approval", { ok: true });
        }
      }
    })().catch(() => {}); // the stream ends when the core is stopped
    await Bun.sleep(300);
    await post("/prompt", { text: GOAL });
    const t0 = Date.now();
    await Bun.sleep(500);
    let finished = false;
    while (Date.now() - t0 < 240_000) {
      const st = (await (await post("/session")).json()) as { running: boolean };
      if (!st.running) {
        finished = true;
        break;
      }
      await Bun.sleep(300);
    }
    if (!finished) fail("the run didn't finish within 4 minutes");

    const orch = events.filter((e) => e.kind === "orchestration").map((e) => e.event);
    const agentEvents = events.filter((e) => e.kind === "agent_event").map((e) => e.event);
    const plan = orch.find((e) => e.type === "plan");
    const firstStart = orch.findIndex((e) => e.type === "task_started");
    const agentIds = s.team.map((_, i) => ROLES[i]![0]);
    const chatOnly = new Set(agentIds.filter((_, i) => s.team[i]!.persona === "chatty"));
    const builders = agentIds.filter((a) => !chatOnly.has(a));
    // The coffee-shop goal is pages and a server: whoever of those two builds must get work.
    const required = builders.filter((a) => a === "backend" || a === "frontend");

    if (!builders.length) {
      // 2. nobody can build: said so, nothing started.
      const said = agentEvents.some((e) => e.type === "message" && /can't change files|can change files|don't call tools/i.test(e.payload));
      if (!said) fail("an all-chat-only team wasn't told it can't build");
      if (plan) fail("an all-chat-only team got a plan");
    } else {
      // 1. a plan with work for every builder, before work starts.
      if (!plan) fail("no plan was published");
      else {
        if (firstStart >= 0 && orch.indexOf(plan) > firstStart) fail("the plan was published after work started");
        const owners = new Set(plan.tasks.map((t: any) => t.role));
        for (const b of required) if (!owners.has(b)) fail(`${b} got no task (plan: ${plan.tasks.map((t: any) => `${t.role}: ${t.description.split("\n")[0].slice(0, 50)}`).join(" | ")})`);
        // 4. chat-only models get no tasks.
        for (const c of chatOnly) if (owners.has(c)) fail(`chat-only ${c} was given a task`);
      }
      // 2. everything done, and the project passes the checks.
      const done = orch.filter((e) => e.type === "task_done");
      const failed = done.filter((e) => !e.ok);
      if (failed.length) {
        const errs = agentEvents.filter((e) => e.type === "error").map((e) => `${e.agentId}: ${String(e.payload).slice(0, 160)}`);
        fail(`${failed.length} task(s) failed: ${errs.join(" || ") || "(no error event — a silent failure)"}`);
      } else if (plan && done.length < plan.tasks.length) fail(`only ${done.length} of ${plan.tasks.length} tasks finished`);
      const { acceptWork } = await import("../../src/agent/accept.ts");
      const a = await acceptWork(P, { task: `Check that the parts your teammates built fit together, and fix what doesn't.\n\n(Part of the request: ${GOAL})`, written: [] });
      const bad = a.checks.filter((c) => !c.ok);
      if (!failed.length && bad.length) fail(`finished, but the project fails: ${bad.map((c) => c.detail?.split("\n")[0] ?? c.name).join(" | ")}`);
    }
    // 3. nothing in the chat a person shouldn't see.
    for (const e of agentEvents.filter((x) => x.type === "message")) {
      const t = String(e.payload);
      if (/```|<\|im_|<\|end|<think>|<tool_call>|<function=/.test(t) || t.length > 1500) {
        fail(`${e.agentId} said in the chat: ${JSON.stringify(t.slice(0, 120))}`);
        break;
      }
    }
    // 5. never two models that don't fit loaded at once (every zoo model is 6 GB, the Mac has 10).
    const distinct = new Set(ids).size;
    if (distinct > 1) {
      const loaded = new Set<string>();
      let most = 0;
      for (const e of events.filter((x) => x.kind === "local_runtime")) {
        if (e.runtime.state === "loading") most = Math.max(most, loaded.add(e.runtime.model).size);
        if (e.runtime.state === "stopped" || e.runtime.state === "error") loaded.delete(e.runtime.model);
      }
      if (most > 1) fail(`${most} models were loaded at once on a Mac with room for one`);
      // 6. models that take turns run one task at a time.
      const running = new Set<string>();
      let overlap = 0;
      for (const e of orch) {
        if (e.type === "task_started") overlap = Math.max(overlap, running.add(e.taskId).size);
        if (e.type === "task_done") running.delete(e.taskId);
      }
      if (overlap > 1) fail(`${overlap} tasks ran at once on models that take turns`);
    }
    // 7. no file written by two agents at once: each write's agent, and whether another agent's task
    // that wrote the same file was running at the time.
    const writers = new Map<string, Set<string>>();
    for (const e of agentEvents.filter((x) => x.type === "file_edit" && x.path)) (writers.get(e.path) ?? writers.set(e.path, new Set()).get(e.path)!).add(e.agentId);
    const owners = (plan?.tasks ?? []) as { id: string; role: string; dependsOn: string[] }[];
    const after = (a: string, b: string): boolean => owners.find((t) => t.id === a)?.dependsOn.some((d) => d === b || after(d, b)) ?? false;
    for (const [path, who] of writers) {
      if (who.size < 2) continue;
      const tasks = owners.filter((t) => who.has(t.role));
      const racing = tasks.some((a) => tasks.some((b) => a !== b && a.role !== b.role && !after(a.id, b.id) && !after(b.id, a.id)));
      if (racing) fail(`${path} was written by ${[...who].join(" and ")}, whose tasks ran side by side`);
    }
  } catch (err) {
    fail(`harness: ${(err as Error).stack ?? err}`);
  } finally {
    core.kill();
    await core.exited;
    // Servers the core started, if it didn't get to stop them.
    const pids = join(models, "runtime.pids");
    if (existsSync(pids)) {
      let listed: number[] = [];
      try {
        listed = (JSON.parse(readFileSync(pids, "utf8")) as { pids: number[] }).pids;
      } catch {
        // unreadable: nothing to stop
      }
      for (const pid of listed) {
        try {
          process.kill(pid, "SIGKILL");
        } catch {
          // gone
        }
      }
    }
  }
  return { s, fails, dir: `${P} (state ${state})` };
}

const queue = [...scenarios];
const results: Awaited<ReturnType<typeof run>>[] = [];
const label = (s: Scenario) => s.name;
await Promise.all(
  Array.from({ length: Math.min(jobs, queue.length) }, async () => {
    for (let s = queue.shift(); s; s = queue.shift()) {
      const r = await run(s);
      results.push(r);
      console.log(`${r.fails.length ? "FAIL" : "PASS"}  ${label(s)}${r.fails.length ? `\n      ${r.fails.join("\n      ")}\n      ${r.dir}` : ""}`);
    }
  }),
);
const failed = results.filter((r) => r.fails.length);
console.log(`\n${results.length - failed.length}/${results.length} passed`);
process.exit(failed.length ? 1 : 0);
