// The checks: the real app against a throwaway project and the scripted model, driving itself
// through every page, overlay, mode and view and asserting the state each leaves behind
// (NITI_DESKTOP_SMOKE in src/ui/harness.rs, which lists what it covers). Each step prints
// `CHECK <name> ok|FAIL <why>`. A failed or missing check, a panic or a stuck run fails it.
// No network, no cost; never touches your state.
//   cargo build && bun scripts/smoke.ts
import { join } from "node:path";
import { fixture } from "../../niti-app/scripts/fixture";

// Every check the walk must report; a new step in harness.rs gets its name here too.
const pages = ["session", "tasks", "tokens", "graph", "dashboard", "models", "settings"];
const settings = ["appearance", "team", "providers", "web", "behaviour", "integrations", "worktree", "history", "about"];
const expected = [
  "core-connected",
  ...pages.map((p) => `page-idle-${p}-dark`),
  ...["palette", "model-picker", "shortcuts"].flatMap((o) => [`${o}-opens`, `${o}-esc-closes`]),
  "rail-collapses",
  "rail-expands",
  "build-plan-toggles",
  "run-finishes-ok",
  "run-asked-approval",
  "run-wrote-files",
  "run-tasks-done",
  "run-counted-tokens",
  ...["dark", "light"].flatMap((th) => pages.map((p) => `page-run-${p}-${th}`)),
  "session-focus-agent",
  "session-file-tab-opens",
  "session-file-tab-closes",
  "output-sheet-opens",
  "output-sheet-esc-closes",
  "task-sheet-opens",
  "graph-project-has-nodes",
  "graph-agents-has-every-agent",
  "graph-project-again-keeps-nodes",
  "graph-search-finds",
  "tokens-all-time-loads",
  "models-recommended-loads",
  "models-all-loads",
  "models-installed-loads",
  "models-sheet-opens",
  "dashboard-inspector-opens",
  ...settings.map((s) => `settings-${s}`),
];

const fx = await fixture();
const bin = join(import.meta.dir, "../target/debug/niti-desktop");
const app = Bun.spawn([bin, fx.project], {
  env: { ...process.env, ...fx.env, NITI_DESKTOP_PREFS: join(fx.state, "desktop.json"), NITI_DESKTOP_SMOKE: "build a tiny reddit replica" },
  stdout: "pipe",
  stderr: "pipe",
});
const timer = setTimeout(() => app.kill(), 180_000);
const out = await new Response(app.stdout).text();
const err = await new Response(app.stderr).text();
const code = await app.exited;
clearTimeout(timer);
fx.stop();

const seen = new Map<string, string>();
for (const m of out.matchAll(/^CHECK (\S+) (ok|FAIL)(?: (.*))?$/gm)) seen.set(m[1], m[2] === "ok" ? "ok" : `FAIL ${m[3] ?? ""}`);
const fails: string[] = [];
for (const name of expected) {
  const r = seen.get(name);
  if (!r) fails.push(`${name}: never ran`);
  else if (r !== "ok") fails.push(`${name}: ${r.slice(5)}`);
}
for (const [name, r] of seen) if (!expected.includes(name) && r !== "ok") fails.push(`${name}: ${r.slice(5)}`);
const run = /SMOKE run done: ok=true approvals=(\d+) diffs=(\d+)/.exec(out);
if (run && (Number(run[1]) < 2 || Number(run[2]) < 2)) fails.push(`expected 2+ approvals and diffs, got ${run[1]} and ${run[2]}`);
if (!/^SMOKE (OK|FAIL)/m.test(out)) fails.push("the walk did not reach the end");
if (/panicked/.test(err)) fails.push(`panic:\n${err.split("\n").filter((l) => /panicked|error/.test(l)).slice(0, 5).join("\n")}`);
if (code !== 0 && !fails.length) fails.push(`exit ${code}`);

const ok = expected.filter((n) => seen.get(n) === "ok").length;
console.log(`${ok}/${expected.length} checks passed`);
if (fails.length) {
  console.log(`\nFAIL\n- ${fails.join("\n- ")}\n\nstderr tail:\n${err.trim().split("\n").slice(-15).join("\n")}`);
  process.exit(1);
}
console.log(`\nPASS  smoke: ${expected.length} checks across every page, overlay, view and a real run`);
