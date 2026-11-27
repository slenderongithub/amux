// The real app against a throwaway project and the scripted model: it sends a goal, answers the
// approvals, then shows every page in both appearances (NITI_DESKTOP_SMOKE in workspace.rs). A
// panic, a stuck run or a missing step fails it. No network, no cost; never touches your state.
//   cargo build && bun scripts/smoke.ts
import { join } from "node:path";
import { fixture } from "../../niti-app/scripts/fixture";

const fx = await fixture();
const bin = join(import.meta.dir, "../target/debug/niti-desktop");
const app = Bun.spawn([bin, fx.project], {
  env: { ...process.env, ...fx.env, NITI_DESKTOP_PREFS: join(fx.state, "desktop.json"), NITI_DESKTOP_SMOKE: "build a tiny reddit replica" },
  stdout: "pipe",
  stderr: "pipe",
});
const timer = setTimeout(() => app.kill(), 120_000);
const out = await new Response(app.stdout).text();
const err = await new Response(app.stderr).text();
const code = await app.exited;
clearTimeout(timer);
fx.stop();
console.log(out.trim());
const pages = (out.match(/^SMOKE page /gm) ?? []).length;
const run = /SMOKE run done: ok=true approvals=(\d+) diffs=(\d+)/.exec(out);
const fails: string[] = [];
if (!run) fails.push("the run did not finish ok");
else if (Number(run[1]) < 2 || Number(run[2]) < 2) fails.push(`expected 2+ approvals and diffs, got ${run[1]} and ${run[2]}`);
// Seven idle pages, then all seven again in both appearances with a run on them.
if (pages !== 21) fails.push(`showed ${pages} of 21 pages`);
if (!out.includes("SMOKE OK")) fails.push("did not reach the end");
if (/panicked/.test(err)) fails.push(`panic:\n${err.split("\n").filter((l) => /panicked|error/.test(l)).slice(0, 5).join("\n")}`);
if (code !== 0 && !fails.length) fails.push(`exit ${code}`);
if (fails.length) {
  console.log(`\nFAIL\n- ${fails.join("\n- ")}\n\nstderr tail:\n${err.trim().split("\n").slice(-15).join("\n")}`);
  process.exit(1);
}
console.log("\nPASS  smoke: a run with approvals, then every page in both appearances");
