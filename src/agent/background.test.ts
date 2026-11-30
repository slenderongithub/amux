import { test, expect } from "bun:test";
import { mkdtempSync, writeFileSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agent, type AgentConfig } from "./agent.ts";
import { Bus } from "../events/bus.ts";
import { Background } from "../tools/background.ts";
import type { Provider, Turn } from "../providers/provider.ts";

const cloud: AgentConfig = { id: "a", provider: "anthropic", model: "claude-x", role: "r", systemPrompt: "s", allowedTools: ["shell"] };

// Plays the given calls in order, one per turn, and records every tool result.
async function play(calls: { name: string; input: Record<string, unknown> }[], files: Record<string, string> = {}, cfg = cloud) {
  const root = mkdtempSync(join(tmpdir(), "niti-bg-"));
  for (const [p, c] of Object.entries(files)) writeFileSync(join(root, p), c);
  const results: string[] = [];
  const offered: string[] = [];
  let n = 0;
  const provider: Provider = {
    async send(_s, turns: Turn[], tools) {
      if (n === 0) offered.push(...tools.map((t) => t.name));
      const last = turns.at(-1);
      if (last?.role === "tool") results.push(last.results[0]!.output);
      const c = calls[n++];
      return c ? { text: "", toolCalls: [{ id: `c${n}`, ...c }] } : { text: "done", toolCalls: [] };
    },
  };
  await new Agent(cfg, provider, new Bus(), { root }).run("go").catch(() => undefined);
  return { root, results, offered };
}

const SERVER = "require('http').createServer((q, r) => r.end('hello from ' + q.url)).listen(+process.argv[2], () => console.log('listening'));";

test("start a server in the background, then query it from the next call", async () => {
  const port = 20000 + Math.floor(Math.random() * 20000);
  const { results, offered } = await play(
    [
      { name: "shell", input: { command: `node server.js ${port}`, background: true } },
      { name: "shell", input: { command: `node -e "fetch('http://127.0.0.1:${port}/x').then(r => r.text()).then(console.log)"` } },
      { name: "shell_output", input: { id: "bg1", wait_ms: 200 } },
      { name: "shell_kill", input: { id: "bg1" } },
      { name: "shell_output", input: { id: "bg1" } },
    ],
    { "server.js": SERVER },
  );
  expect(offered).toEqual(expect.arrayContaining(["shell", "shell_output", "shell_kill"]));
  expect(results[0]).toStartWith("started bg1, still running\nlistening");
  expect(results[1]).toBe("exit 0\nhello from /x\n");
  expect(results[2]).toStartWith("bg1 running");
  expect(results[3]).toStartWith("stopped bg1");
  expect(results[4]).toStartWith("error: no background process bg1");
});

test("a quick command started in the background reports its exit and output", async () => {
  const { results } = await play([{ name: "shell", input: { command: "echo done-quickly", background: true } }]);
  expect(results[0]).toBe("bg1 exited with 0\ndone-quickly\n");
});

test("whatever a run leaves running is stopped when the run ends", async () => {
  const { root } = await play([{ name: "shell", input: { command: "node ticker.js", background: true } }], {
    "ticker.js": "setInterval(() => require('fs').appendFileSync('ticks.txt', 'x'), 20);",
  });
  const a = statSync(join(root, "ticks.txt")).size;
  await Bun.sleep(300);
  expect(statSync(join(root, "ticks.txt")).size).toBe(a);
});

test("a local model gets no background tools, and background: true just runs in the foreground", async () => {
  const local: AgentConfig = { ...cloud, provider: "local", model: "m", profile: "local" };
  const { results, offered } = await play([{ name: "shell", input: { command: "echo", args: ["hi"], background: true } }], {}, local);
  expect(offered).not.toContain("shell_output");
  expect(results[0]).toBe("exit 0\nhi\n");
});

test("at most four run at once; output nobody read is kept newest-first", async () => {
  const bg = new Background();
  const root = mkdtempSync(join(tmpdir(), "niti-bg-"));
  for (let i = 0; i < 4; i++) await bg.start(root, "sleep", ["5"], "sleep 5", { yieldMs: 10 });
  expect(await bg.start(root, "sleep", ["5"], "sleep 5", { yieldMs: 10 })).toStartWith("error: 4 background processes are already running");
  bg.killAll();
  const loud = await bg.start(root, "node", ["-e", "process.stdout.write('y'.repeat(50000))"], "loud", { yieldMs: 2000 });
  expect(loud).toContain("characters skipped; this is the newest output");
  bg.killAll();
});
