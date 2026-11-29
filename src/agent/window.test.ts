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
