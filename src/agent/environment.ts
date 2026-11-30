// A snapshot of where the agent is working, in the system prompt, so its first turns go to the task
// instead of finding out what the machine has. The one structural change Meta-Harness's search kept
// on TerminalBench-2 (Lee et al., 2026, appendix B.3) was exactly this: gather the working
// directory, the languages and package managers on the machine, and hand them over before the
// first turn. It removed the 2–4 turns agents spent on `which node`, `python --version` and
// `ls`. Claude Code and Codex both open with the same kind of block (date, platform, git state).
//
// Taken once per engine and kept: the system prompt heads the provider's cache prefix, so a
// snapshot that changed on every run would cost the cached prefix on every run. It says it is a
// snapshot, so the model knows the git state may have moved since.
//
// Cheap by construction: marker files are read, never walked, and each version probe is one
// `--version` with a short timeout that fails silently. An unusual machine gets a shorter block,
// never a broken prompt.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { detectChecks } from "./verify.ts";

// The runtimes a project's own files point at. A folder with none of them (a new project from an
// empty directory) gets the general ones, because what to write it in is still open.
const MARKERS: [string, string[]][] = [
  ["package.json", ["node", "bun"]],
  ["bun.lock", ["bun"]],
  ["bun.lockb", ["bun"]],
  ["deno.json", ["deno"]],
  ["pyproject.toml", ["python3", "uv"]],
  ["requirements.txt", ["python3"]],
  ["setup.py", ["python3"]],
  ["go.mod", ["go"]],
  ["Cargo.toml", ["cargo"]],
  ["Gemfile", ["ruby"]],
  ["pom.xml", ["java"]],
  ["build.gradle", ["java"]],
];
const GENERAL = ["node", "bun", "python3"];

export type Probe = (command: string, args: string[]) => string | undefined;

// The command's output (stdout, else stderr: `java -version` writes there), or undefined when it is
// missing, fails or hangs. "" is a real answer: a clean `git status --porcelain` prints nothing.
const spawnProbe: Probe = (command, args) => {
  try {
    const r = spawnSync(command, args, { encoding: "utf8", timeout: 2_000, stdio: ["ignore", "pipe", "pipe"] });
    if (r.status !== 0) return undefined;
    return (r.stdout || r.stderr || "").trim();
  } catch {
    return undefined;
  }
};

const VERSION_ARGS: Record<string, string[]> = { go: ["version"], java: ["-version"] };

// "v22.3.0" / "Python 3.13.1" / "go version go1.23.2 darwin/arm64" → the first version-shaped token.
function versionOf(out: string): string {
  const line = out.split("\n")[0]!.trim();
  return /\d+\.\d+(?:\.\d+)?/.exec(line)?.[0] ?? line.slice(0, 40);
}

function packageManager(root: string): string | undefined {
  const has = (f: string) => existsSync(join(root, f));
  if (has("bun.lock") || has("bun.lockb")) return "bun";
  if (has("pnpm-lock.yaml")) return "pnpm";
  if (has("yarn.lock")) return "yarn";
  if (has("package-lock.json")) return "npm";
  if (has("uv.lock")) return "uv";
  if (has("poetry.lock")) return "poetry";
  return undefined;
}

// The project's scripts that check or test it, by name, so "run the tests" needs no reading of
// package.json first. Only the names: the commands themselves are the project's business.
function scriptNames(root: string): string[] {
  try {
    const scripts = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).scripts ?? {};
    return Object.keys(scripts).filter((s) => /^(test|typecheck|type-check|check|lint|build|dev|start)(:|$)/.test(s)).slice(0, 8);
  } catch {
    return [];
  }
}

function gitState(root: string, probe: Probe): string {
  const branch = probe("git", ["-C", root, "rev-parse", "--abbrev-ref", "HEAD"]);
  if (!branch) return "not a git repository";
  // --porcelain prints one line per changed path; only the count goes in the prompt.
  const status = probe("git", ["-C", root, "status", "--porcelain"]);
  const n = status === undefined ? undefined : status ? status.split("\n").length : 0;
  return `on branch ${branch}${n === undefined ? "" : n === 0 ? ", clean" : `, ${n} uncommitted change${n === 1 ? "" : "s"}`}`;
}

export interface EnvironmentOptions {
  probe?: Probe;
  now?: Date;
  platform?: string;
  arch?: string;
  git?: boolean; // false for a root too broad to ask git about (the home folder)
  checks?: string[]; // what the engine will actually run (agents.yaml `verify:`); detected when absent
}

export function environmentSection(root: string, opts: EnvironmentOptions = {}): string {
  const probe = opts.probe ?? spawnProbe;
  const now = opts.now ?? new Date();
  const platform = opts.platform ?? process.platform;
  const arch = opts.arch ?? process.arch;
  const os = platform === "darwin" ? "macOS" : platform === "win32" ? "Windows" : platform === "linux" ? "Linux" : platform;

  const wanted = new Set<string>();
  for (const [file, runtimes] of MARKERS) if (existsSync(join(root, file))) runtimes.forEach((r) => wanted.add(r));
  if (wanted.size === 0) GENERAL.forEach((r) => wanted.add(r));
  const found: string[] = [];
  const missing: string[] = [];
  for (const r of wanted) {
    const out = probe(r, VERSION_ARGS[r] ?? ["--version"]);
    if (out) found.push(`${r} ${versionOf(out)}`);
    else missing.push(r);
  }

  const lines = [`- Date: ${now.toISOString().slice(0, 10)}. Platform: ${os} (${arch}).`];
  if (opts.git !== false) lines.push(`- Git: ${gitState(root, probe)}.`);
  if (found.length) lines.push(`- Installed: ${found.join(", ")}.${missing.length ? ` Not installed: ${missing.join(", ")}.` : ""}`);
  else if (missing.length) lines.push(`- Not installed: ${missing.join(", ")}.`);
  const pm = packageManager(root);
  if (pm) lines.push(`- Package manager: ${pm} (from the lockfile).`);
  const scripts = scriptNames(root);
  if (scripts.length) lines.push(`- package.json scripts: ${scripts.join(", ")}.`);
  const checks = opts.checks ?? detectChecks(root).map((c) => c.name);
  if (checks.length) lines.push(`- niti checks your changes with: ${checks.join(", ")}.`);

  return `\n\nEnvironment (a snapshot from when this session started):\n${lines.join("\n")}`;
}
