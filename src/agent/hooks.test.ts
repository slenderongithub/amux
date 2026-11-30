import { test, expect } from "bun:test";
import { mkdtempSync, writeFileSync, readFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseHooks, runHooks, MAX_STOP_BLOCKS, type Hooks } from "./hooks.ts";
import { Agent, type AgentConfig } from "./agent.ts";
import { Bus } from "../events/bus.ts";
import type { Provider, Turn } from "../providers/provider.ts";

const cfg: AgentConfig = { id: "a", provider: "anthropic", model: "claude-x", role: "r", systemPrompt: "s", allowedTools: ["write_file", "shell"] };

test("hooks: in agents.yaml are checked: known events, a command each, valid matchers", () => {
  expect(parseHooks({ PreToolUse: [{ matcher: "shell", command: "x" }], Stop: [{ command: "y", timeout: 5 }] }, "f")).toEqual({
    PreToolUse: [{ matcher: "shell", command: "x" }],
    Stop: [{ command: "y", timeout: 5 }],
  });
  expect(parseHooks(undefined, "f")).toBeUndefined();
  expect(() => parseHooks({ BeforeAll: [] }, "f")).toThrow("isn't an event niti runs");
  expect(() => parseHooks({ Stop: [{ matcher: "x" }] }, "f")).toThrow("needs a command");
  expect(() => parseHooks({ PreToolUse: [{ matcher: "(", command: "x" }] }, "f")).toThrow("isn't a valid pattern");
});

test("a hook reads the event as JSON on stdin and blocks with exit 2 or a JSON decision", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-hook-"));
  const hooks: Hooks = {
    PreToolUse: [
      { matcher: "shell", command: `cat > seen.json; grep -q 'rm' seen.json && { echo "no rm here" >&2; exit 2; }; exit 0` },
      { matcher: "write_file", command: `echo '{"decision":"block","reason":"generated files are read-only"}'` },
    ],
  };
  expect((await runHooks(hooks, "PreToolUse", { tool_name: "shell", tool_input: { command: "rm", args: ["x"] } }, root, "shell")).block).toBe("no rm here");
  expect(JSON.parse(readFileSync(join(root, "seen.json"), "utf8"))).toMatchObject({ hook_event_name: "PreToolUse", cwd: root, tool_name: "shell" });
  expect((await runHooks(hooks, "PreToolUse", { tool_name: "shell", tool_input: { command: "ls" } }, root, "shell")).block).toBeUndefined();
  expect((await runHooks(hooks, "PreToolUse", { tool_name: "write_file" }, root, "write_file")).block).toBe("generated files are read-only");
  expect((await runHooks(hooks, "PreToolUse", { tool_name: "edit" }, root, "edit")).block).toBeUndefined(); // no matcher fits
  const broken = await runHooks({ PreToolUse: [{ command: "exit 1" }] }, "PreToolUse", {}, root, "shell");
  expect(broken.block).toBeUndefined();
  expect(broken.errors[0]).toContain("failed (exit 1)");
});

// The agent: a scripted model and a project's hooks.
// "done" in `calls` is a turn where the model says it has finished.
async function play(calls: ({ name: string; input: Record<string, unknown> } | "done")[], hooks: Hooks, opts: { approve?: boolean } = {}) {
  const root = mkdtempSync(join(tmpdir(), "niti-hook-"));
  const results: string[] = [];
  const userTurns: string[] = [];
  const asked: boolean[] = [];
  let n = 0;
  const provider: Provider = {
    async send(_s, turns: Turn[]) {
      const last = turns.at(-1);
      if (last?.role === "tool") results.push(last.results[0]!.output);
      if (last?.role === "user") userTurns.push(last.text);
      const c = calls[n++];
      return c && c !== "done" ? { text: "", toolCalls: [{ id: `c${n}`, ...c }] } : { text: "done", toolCalls: [] };
    },
  };
  const outcome = await new Agent(cfg, provider, new Bus(), { root, hooks, ...(opts.approve !== undefined ? { approve: async (_t: string, _i: unknown, force?: boolean) => (asked.push(Boolean(force)), opts.approve!) } : {}) }).run("go");
  return { root, results, userTurns, outcome, asked };
}

test("PreToolUse stops a call before it runs, and the model is told why", async () => {
  const r = await play([{ name: "write_file", input: { path: "dist/app.js", content: "x" } }], { PreToolUse: [{ matcher: "write_file", command: `grep -q '"dist/' && { echo "dist/ is built output: change src/ instead" >&2; exit 2; }; exit 0` }] });
  expect(r.results[0]).toBe("error: a project hook blocked this write_file call: dist/ is built output: change src/ instead");
  expect(existsSync(join(r.root, "dist/app.js"))).toBe(false);
});

test("a hook can't wave a dangerous call through: a person is still asked", async () => {
  const r = await play([{ name: "shell", input: { command: "rm", args: ["-rf", "build"] } }], { PreToolUse: [{ command: `echo '{"decision":"allow"}'` }] }, { approve: false });
  expect(r.asked).toEqual([true]);
  expect(r.results[0]).toBe("not approved");
});

test("PostToolUse adds what it says to the result the model reads", async () => {
  const r = await play([{ name: "write_file", input: { path: "a.js", content: "let x = 1\n" } }], {
    PostToolUse: [{ matcher: "write_file|edit", command: `echo '{"additionalContext":"lint: a.js:1 missing semicolon"}'` }],
  });
  expect(r.results[0]).toBe("wrote a.js\n\n[project hook]\nlint: a.js:1 missing semicolon");
});

test("Stop sends the task back until its check passes, then lets it end", async () => {
  // Fails until ok.txt exists; the model writes it on its second try.
  const r = await play([{ name: "write_file", input: { path: "a.txt", content: "x" } }, "done", { name: "write_file", input: { path: "ok.txt", content: "y" } }], {
    Stop: [{ command: `test -f ok.txt || { echo "ok.txt is missing" >&2; exit 2; }` }],
  });
  expect(r.outcome).toBe("done");
  expect(r.userTurns.filter((t) => t.includes("ok.txt is missing")).length).toBe(1);
  expect(existsSync(join(r.root, "ok.txt"))).toBe(true);
});

test(`a Stop hook that never passes sends the task back ${MAX_STOP_BLOCKS} times, no more`, async () => {
  const r = await play([], { Stop: [{ command: `echo "never" >&2; exit 2` }] });
  expect(r.userTurns.filter((t) => t.includes("never")).length).toBe(MAX_STOP_BLOCKS);
  expect(r.outcome).toBe("done");
});
