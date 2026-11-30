// Hooks: commands a project runs at points in an agent's loop, the way Claude Code's do (its hooks
// reference: JSON on stdin, a tool-name matcher, exit 2 to block with stderr as the reason). Prompt
// rules fail under a stubborn model or an injected instruction; a hook is code, so it holds. The
// common uses: a formatter or linter after every edit, a project rule a permission pattern can't
// express, a check before a task may end.
//
//   hooks:                                   # .niti/agents.yaml
//     PreToolUse:  [{ matcher: "shell", command: ".niti/hooks/no-prod.sh" }]
//     PostToolUse: [{ matcher: "write_file|edit|apply_patch", command: "npx prettier --write --log-level warn ." }]
//     Stop:        [{ command: "npm test --silent" }]
//
// - PreToolUse runs after the call's arguments are checked and before anything is asked or run. It
//   can block the call (exit 2, or {"decision":"block","reason":…} on stdout); it can never allow
//   one, so a hook can't open a door the safety checks closed.
// - PostToolUse runs after a call succeeded. What it says (stderr on exit 2, or {"additionalContext"})
//   is appended to the tool's result for the model to read.
// - Stop runs when a task is about to end. Exit 2 (or {"decision":"block"}) sends its reason back as
//   the next turn, at most MAX_STOP_BLOCKS times a run, so a check that never passes can't loop forever.
//
// Commands come only from agents.yaml, which niti reads only once the folder is trusted (trust/), and
// which an agent can't write without a person's yes (isSensitiveConfigWrite). They run as the user,
// in the project root, with niti's scrubbed environment, like Claude Code's.
import { spawn } from "node:child_process";
import { childEnv } from "../tools/tools.ts";

export type HookEvent = "PreToolUse" | "PostToolUse" | "Stop";
export interface Hook {
  matcher?: string; // a regex on the tool name ("" or "*" or absent: every tool); unused for Stop
  command: string; // run by /bin/sh -c
  timeout?: number; // seconds, default 60
}
export type Hooks = Partial<Record<HookEvent, Hook[]>>;

export const MAX_STOP_BLOCKS = 3;
const EVENTS: HookEvent[] = ["PreToolUse", "PostToolUse", "Stop"];

// `hooks:` from agents.yaml. A malformed entry throws with where it is, like `permissions:` does.
export function parseHooks(raw: unknown, where: string): Hooks | undefined {
  if (raw == null) return undefined;
  if (typeof raw !== "object" || Array.isArray(raw)) throw new Error(`${where}: 'hooks' must be a mapping of event → list of { matcher, command }`);
  const out: Hooks = {};
  for (const [event, list] of Object.entries(raw as Record<string, unknown>)) {
    if (!EVENTS.includes(event as HookEvent)) throw new Error(`${where}: hooks.${event} isn't an event niti runs (${EVENTS.join(", ")})`);
    if (!Array.isArray(list)) throw new Error(`${where}: hooks.${event} must be a list`);
    out[event as HookEvent] = list.map((h, i) => {
      const r = (h ?? {}) as Record<string, unknown>;
      if (typeof r.command !== "string" || !r.command.trim()) throw new Error(`${where}: hooks.${event}[${i}] needs a command`);
      if (r.matcher !== undefined && typeof r.matcher !== "string") throw new Error(`${where}: hooks.${event}[${i}].matcher must be a string`);
      if (typeof r.matcher === "string" && r.matcher !== "*") {
        try {
          new RegExp(r.matcher);
        } catch {
          throw new Error(`${where}: hooks.${event}[${i}].matcher isn't a valid pattern: ${r.matcher}`);
        }
      }
      return { command: r.command, ...(typeof r.matcher === "string" ? { matcher: r.matcher } : {}), ...(typeof r.timeout === "number" ? { timeout: r.timeout } : {}) };
    });
  }
  return out;
}

export interface HookResult {
  block?: string; // the reason, when a hook blocked
  context: string[]; // what hooks added for the model
  errors: string[]; // hooks that failed to run (shown to the person, never block)
}

const matches = (h: Hook, tool?: string) => !h.matcher || h.matcher === "*" || tool === undefined || new RegExp(`^(?:${h.matcher})$`).test(tool);

// Runs every hook for `event` that matches `tool`, in order; the first block stops the rest.
export async function runHooks(hooks: Hooks | undefined, event: HookEvent, input: Record<string, unknown>, root: string, tool?: string): Promise<HookResult> {
  const result: HookResult = { context: [], errors: [] };
  for (const h of hooks?.[event] ?? []) {
    if (!matches(h, tool)) continue;
    const r = await exec(h.command, JSON.stringify({ hook_event_name: event, cwd: root, ...input }), root, (h.timeout ?? 60) * 1000);
    let json: Record<string, unknown> | undefined;
    try {
      const t = r.stdout.trim();
      if (t.startsWith("{")) json = JSON.parse(t) as Record<string, unknown>;
    } catch {
      json = undefined;
    }
    if (typeof json?.additionalContext === "string" && json.additionalContext) result.context.push(json.additionalContext);
    const blocked = r.code === 2 || json?.decision === "block";
    if (blocked && event !== "PostToolUse") {
      result.block = (typeof json?.reason === "string" && json.reason) || r.stderr.trim() || `blocked by the hook \`${h.command}\``;
      return result;
    }
    if (blocked) result.context.push((typeof json?.reason === "string" && json.reason) || r.stderr.trim());
    else if (r.code !== 0) result.errors.push(`hook \`${h.command}\` failed (exit ${r.code})${r.stderr.trim() ? `: ${r.stderr.trim().split("\n")[0]}` : ""}`);
  }
  return result;
}

function exec(command: string, stdin: string, cwd: string, timeoutMs: number): Promise<{ code: number; stdout: string; stderr: string }> {
  return new Promise((res) => {
    const child = spawn("/bin/sh", ["-c", command], { cwd, env: childEnv(), stdio: ["pipe", "pipe", "pipe"] });
    let stdout = "";
    let stderr = "";
    const cap = (s: string, d: unknown) => (s.length > 20_000 ? s : s + String(d));
    child.stdout.on("data", (d) => (stdout = cap(stdout, d)));
    child.stderr.on("data", (d) => (stderr = cap(stderr, d)));
    const timer = setTimeout(() => {
      child.kill("SIGKILL");
      res({ code: -1, stdout, stderr: `${stderr}\n[timed out after ${timeoutMs / 1000}s]` });
    }, timeoutMs);
    child.on("error", (err) => {
      clearTimeout(timer);
      res({ code: -1, stdout, stderr: String(err) });
    });
    child.on("close", (code) => {
      clearTimeout(timer);
      res({ code: code ?? -1, stdout, stderr });
    });
    child.stdin.on("error", () => undefined); // a hook that ignores its input closes the pipe early
    child.stdin.end(stdin);
  });
}
