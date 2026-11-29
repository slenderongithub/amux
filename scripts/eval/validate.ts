// Proves every task with hidden tests is gradeable before a model ever runs it. Benchmarks that
// skipped this shipped broken tasks: the SWE-Bench Pro V2 audit repaired or removed 66% of 731
// tasks, and Anthropic's CORE-Bench audit took a model from 42% to 95% by fixing graders. For each
// task:
//
//   - the untouched fixture fails (else the task measures nothing);
//   - the reference solution passes (else the task can't be solved as written);
//   - gaming it fails: emptying a protected test file without fixing the code still fails (the
//     grader puts protected files back before it runs anything).
//
// A restraint task (an empty solution: the right answer is to change nothing) is checked the other
// way round: changing nothing passes, and editing its source fails.
//
//   bun scripts/eval/validate.ts            (every task with a solution)
//   bun scripts/eval/validate.ts make-it    (names containing "make-it")
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { TASKS, type Task } from "./tasks.ts";
import { grade, DELETE } from "./grade.ts";

const only = process.argv[2] ?? "";

function fixture(task: Task, over: Record<string, string> = {}): string {
  const dir = mkdtempSync(join(tmpdir(), "niti-validate-"));
  for (const [path, content] of Object.entries({ ...task.files, ...over })) {
    if (content === DELETE) continue;
    mkdirSync(dirname(join(dir, path)), { recursive: true });
    writeFileSync(join(dir, path), content);
  }
  return dir;
}

function graded(task: Task, over?: Record<string, string>): string | null {
  const dir = fixture(task, over);
  try {
    return grade(task, dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

let bad = 0;
for (const task of TASKS.filter((t) => t.solution && t.name.includes(only))) {
  const problems: string[] = [];
  const restraint = Object.keys(task.solution!).length === 0;
  const untouched = graded(task);
  if (restraint) {
    if (untouched !== null) problems.push(`changing nothing should pass, but: ${untouched}`);
    const source = Object.keys(task.files).find((f) => f.startsWith("src/"));
    if (source && graded(task, { [source]: `${task.files[source]}// edited\n` }) === null) problems.push(`editing ${source} still passes`);
  } else if (untouched === null) {
    problems.push("the untouched fixture already passes: the task measures nothing");
  }
  const solved = graded(task, task.solution);
  if (solved !== null) problems.push(`the reference solution fails: ${solved}`);
  for (const p of task.protect ?? []) {
    if (graded(task, { [p]: "" }) === null) problems.push(`emptying ${p} without fixing anything passes`);
  }
  if (problems.length) {
    bad++;
    console.log(`  BAD   ${task.name}\n${problems.map((p) => `          ${p}`).join("\n")}`);
  } else {
    console.log(`  ok    ${task.name}${restraint ? "" : `  (untouched fails: ${untouched})`}`);
  }
}
console.log(bad ? `\n  ${bad} task(s) can't be trusted` : "\n  every task is gradeable");
process.exit(bad ? 1 : 0);
