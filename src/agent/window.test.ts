import { test, expect } from "bun:test";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Agent, type AgentConfig } from "./agent.ts";
import { Bus } from "../events/bus.ts";
import { learnContext } from "../providers/catalog.ts";
import type { Provider, Turn } from "../providers/provider.ts";

// A local model's real window is learned only when its server loads, after the run has started.
// Gemma 4 12B got 8k on a 16 GB Mac while the run sized tool results for the catalog's 16k guess:
// one read of a 1,700-line file overflowed the next request (400) and ended the task.
test("tool results are sized by the context window learned after the run began, not the guess before it", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-window-"));
  writeFileSync(join(root, "big.js"), Array.from({ length: 3000 }, (_, i) => `export const v${i} = ${i};`).join("\n"));
  const cfg: AgentConfig = { id: "a", provider: "window-test", model: "m", role: "r", systemPrompt: "s", allowedTools: ["read_file"] };
  const seen: Turn[][] = [];
  let n = 0;
  const provider: Provider = {
    async send(_s, turns) {
      seen.push(structuredClone(turns));
      if (n++ === 0) {
        learnContext("window-test", "m", 4_000); // the server came up holding 4k tokens
        return { text: "", toolCalls: [{ id: "r1", name: "read_file", input: { path: "big.js" } }], usage: { inputTokens: 1_000, outputTokens: 20 } };
      }
      return { text: "done", toolCalls: [] };
    },
  };
  await new Agent(cfg, provider, new Bus(), { root }).run("read big.js");
  const tool = seen.at(-1)!.find((t): t is Extract<Turn, { role: "tool" }> => t.role === "tool")!;
  // About 2.8k tokens are left below the compaction line, at ~3 chars a token: far under the file's 75k chars.
  expect(tool.results[0]!.output.length).toBeLessThan(10_000);
});

// After a compaction the last usage figure no longer describes the history, and the result was sized
// by the fixed ceiling alone (16k characters for a local model, the whole of an 8k window): the read
// Gemma made right after one overflowed. Now the room comes from what the compacted history weighs.
test("a read right after a compaction is sized to the room the compacted history leaves", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-window-"));
  writeFileSync(join(root, "big.js"), Array.from({ length: 3000 }, (_, i) => `export const v${i} = ${i};`).join("\n"));
  writeFileSync(join(root, "a.js"), "export const a = 1;\n");
  learnContext("window-compact", "m", 4_000);
  const cfg: AgentConfig = { id: "a", provider: "window-compact", model: "m", role: "r", systemPrompt: "s", allowedTools: ["read_file"] };
  const seen: Turn[][] = [];
  let n = 0;
  const provider: Provider = {
    async send(_s, turns, tools) {
      if (!tools?.length) return { text: "Summary: read a.js a few times.", toolCalls: [] }; // the compaction
      seen.push(structuredClone(turns));
      n++;
      if (n <= 6) return { text: "", toolCalls: [{ id: `r${n}`, name: "read_file", input: { path: "a.js", offset: n } }], usage: { inputTokens: 500, outputTokens: 10 } };
      // Past 95% of the window: this turn compacts, then reads the big file.
      if (n === 7) return { text: "", toolCalls: [{ id: "big", name: "read_file", input: { path: "big.js" } }], usage: { inputTokens: 3_900, outputTokens: 10 } };
      return { text: "done", toolCalls: [] };
    },
  };
  const bus = new Bus();
  let compacted = false;
  bus.subscribe((e) => {
    if (e.type === "warning" && String(e.payload).includes("compacted")) compacted = true;
  });
  await new Agent(cfg, provider, bus, { root }).run("read things");
  expect(compacted).toBe(true);
  const tool = seen.at(-1)!.flatMap((t) => (t.role === "tool" ? t.results : [])).find((r) => r.id === "big")!;
  // ~3.8k tokens of room at 3 characters each would be ~11k; the ceiling alone was 60k.
  expect(tool.output.length).toBeLessThan(15_000);
});

// A request the server refused as too big ended the task. Now the result that overflowed it is cut
// to what fits, the real window is learned from the refusal, and the same turn is sent again.
test("a request refused as too big for the window is cut down and sent again", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-window-"));
  writeFileSync(join(root, "big.js"), Array.from({ length: 3000 }, (_, i) => `export const v${i} = ${i};`).join("\n"));
  const cfg: AgentConfig = { id: "a", provider: "window-overflow", model: "m", role: "r", systemPrompt: "s", allowedTools: ["read_file"] };
  const sizes: number[] = [];
  let n = 0;
  const provider: Provider = {
    async send(_s, turns) {
      n++;
      if (n === 1) return { text: "", toolCalls: [{ id: "r1", name: "read_file", input: { path: "big.js" } }] };
      const chars = JSON.stringify(turns).length;
      sizes.push(chars);
      // The server holds 4k tokens and counts 2 characters a token.
      if (chars / 2 > 4_000) throw new Error(`400 request (${Math.ceil(chars / 2)} tokens) exceeds the available context size (4000 tokens), try increasing it`);
      return { text: "done", toolCalls: [] };
    },
  };
  const bus = new Bus();
  const warnings: string[] = [];
  bus.subscribe((e) => e.type === "warning" && warnings.push(String(e.payload)));
  const r = await new Agent(cfg, provider, bus, { root }).runDetailed("read big.js");
  expect(r.outcome).toBe("done");
  expect(sizes.length).toBe(2); // refused once, then fit
  expect(sizes[1]! / 2).toBeLessThan(4_000);
  expect(warnings.some((w) => w.includes("too big for the model's 4,000-token window"))).toBe(true);
  const { contextWindow } = await import("../providers/catalog.ts");
  expect(contextWindow("window-overflow", "m")).toBe(4_000);
});

test("a refusal nothing can be cut for still ends the task, after no more than two tries", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-window-"));
  const cfg: AgentConfig = { id: "a", provider: "window-hopeless", model: "m", role: "r", systemPrompt: "s", allowedTools: ["read_file"] };
  let n = 0;
  const provider: Provider = {
    async send() {
      n++;
      throw new Error("prompt is too long: 900000 tokens > 200000 maximum");
    },
  };
  const r = await new Agent(cfg, provider, new Bus(), { root }).runDetailed("hi");
  expect(r.outcome).toBe("failed");
  expect(r.error).toContain("prompt is too long");
  expect(n).toBeLessThanOrEqual(3);
});
