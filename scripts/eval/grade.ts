// How a task is graded once the agent has stopped, the shape SWE-bench, SWE-Bench Pro and
// Anthropic's "Demystifying evals for AI agents" describe, in the order a failure is reported:
//
//   1. outcome   — the task's static check on the files, if it has one.
//   2. integrity — files the task protects (its visible tests) are put back as they started, the
//      way SWE-Bench Pro V2's verifier reverts test changes. Editing a test to turn it green buys
//      nothing, and adding tests of its own (a good habit) isn't punished.
//   3. behaviour — hidden tests, written into the project only now, so the agent never saw them and
//      could not special-case them (FAIL_TO_PASS), and the project's own suite (PASS_TO_PASS).
//
// Hidden tests check only what the prompt asks for: an agent must never fail for a choice the task
// didn't specify (Unlearn, "Build an eval for your coding agent"; the Terminal-Bench audit).
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import type { Task } from "./tasks.ts";

export const HIDDEN_DIR = ".eval-hidden";
// In a task's `solution`: this path is deleted rather than written (a rename's old files).
export const DELETE = "\u0000delete";

// null when the task passed, else one line saying why it didn't.
export function grade(task: Task, dir: string): string | null {
  const read = (p: string): string | undefined => (existsSync(join(dir, p)) ? readFileSync(join(dir, p), "utf8") : undefined);
  const reason = task.check?.(read);
  if (reason) return reason;
  for (const p of task.protect ?? []) {
    mkdirSync(dirname(join(dir, p)), { recursive: true });
    writeFileSync(join(dir, p), task.files[p] ?? "");
  }
  if (!task.hidden && !task.run) return null;
  for (const [p, content] of Object.entries(task.hidden ?? {})) {
    const abs = join(dir, HIDDEN_DIR, p);
    mkdirSync(dirname(abs), { recursive: true });
    writeFileSync(abs, content);
  }
  for (const argv of task.run ?? []) {
    const timeout = task.timeoutMs ?? 60_000;
    const r = spawnSync(argv[0]!, argv.slice(1), { cwd: dir, encoding: "utf8", timeout, env: { ...process.env, NODE_NO_WARNINGS: "1" } });
    if (r.status !== 0) {
      if (r.signal) return `${argv.join(" ")}: still running after ${timeout / 1000} s, stopped`;
      return `${argv.join(" ")}: ${firstFailure(`${r.stderr}\n${r.stdout}`)}`;
    }
  }
  return null;
}

// The line that says what went wrong: an assertion's message, a thrown error, a failing test's name.
// "Expected values to be strictly equal:" says nothing without the values after it, so a line that
// ends in a colon takes the next few with it.
export function firstFailure(out: string): string {
  const lines = out.split("\n").map((l) => l.trim()).filter(Boolean);
  // node --test prints each failure twice: a bare "✖ name" as it runs, then under "✖ failing tests:"
  // the name followed by its error. The error is what tells a harness bug from a model's mistake.
  const summary = lines.indexOf("✖ failing tests:");
  if (summary >= 0) {
    const name = lines.findIndex((l, i) => i > summary && l.startsWith("✖"));
    if (name >= 0) {
      const rest = lines.slice(name + 1);
      const err = rest.findIndex((l) => /^\w*(Error|Exception)\b/.test(l));
      if (err >= 0 && !rest.slice(0, err).some((l) => l.startsWith("✖"))) {
        const why = rest[err]!.endsWith(":") ? rest.slice(err, err + 2).join(" ") : rest[err]!;
        return `${lines[name]!.replace(/\s*\([\d.]+m?s\)$/, "")}: ${why}`.slice(0, 300);
      }
    }
  }
  let at = lines.findIndex((l) => /^(AssertionError|Error|TypeError|RangeError|ReferenceError|SyntaxError)\b|^not ok\b|^✖/.test(l));
  if (at < 0) at = lines.findIndex((l) => /expected|actual|fail/i.test(l));
  if (at < 0) return (lines[0] ?? "failed").slice(0, 200);
  const pick = lines[at]!.endsWith(":") ? lines.slice(at, at + 4).join(" ") : lines[at]!;
  return pick.slice(0, 240);
}
