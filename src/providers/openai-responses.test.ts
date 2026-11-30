import { test, expect } from "bun:test";
import { OpenAIResponsesProvider, toInput } from "./openai-responses.ts";
import type { Turn } from "./provider.ts";

// No key, no network: the SDK client is swapped for a recorder, as in openai.test.ts.
function withStub(p: OpenAIResponsesProvider, reply: unknown) {
  const seen: { params?: any } = {};
  (p as unknown as { client: unknown }).client = { responses: { create: async (params: any) => ((seen.params = params), reply) } };
  return seen;
}

const reasoning = { type: "reasoning", id: "rs_1", summary: [], encrypted_content: "gAAA…" };
const call = { type: "function_call", id: "fc_1", call_id: "call_1", name: "read_file", arguments: '{"path":"a.ts"}', status: "completed" };
const response = (output: unknown[], extra: Record<string, unknown> = {}) => ({
  id: "resp_1",
  status: "completed",
  output,
  usage: { input_tokens: 1200, output_tokens: 80, input_tokens_details: { cached_tokens: 1024 }, output_tokens_details: { reasoning_tokens: 60 } },
  ...extra,
});

test("a request is stateless Responses: instructions, the history as items, function tools, nothing stored", async () => {
  const p = new OpenAIResponsesProvider("gpt-6.1-sol", "k", undefined, "high", { cacheKey: "niti-lead", maxOutput: 8000 });
  const seen = withStub(p, response([reasoning, call]));
  const out = await p.send("SYS", [{ role: "user", text: "fix it" }], [{ name: "read_file", description: "read", parameters: { type: "object", properties: {} } }]);
  expect(seen.params).toMatchObject({
    model: "gpt-6.1-sol",
    instructions: "SYS",
    input: [{ role: "user", content: "fix it" }],
    store: false,
    include: ["reasoning.encrypted_content"],
    reasoning: { effort: "high" },
    prompt_cache_key: "niti-lead",
    max_output_tokens: 8000,
    tools: [{ type: "function", name: "read_file", description: "read", parameters: { type: "object", properties: {} }, strict: false }],
  });
  expect(out.toolCalls).toEqual([{ id: "call_1", name: "read_file", input: { path: "a.ts" } }]);
  expect(out.usage).toEqual({ inputTokens: 1200, outputTokens: 80, cacheReadTokens: 1024, reasoningTokens: 60 });
});

test("the next request replays the reply's output — encrypted reasoning first — then the tool's result", async () => {
  const turns: Turn[] = [
    { role: "user", text: "fix it" },
    { role: "assistant", text: "", toolCalls: [{ id: "call_1", name: "read_file", input: { path: "a.ts" } }], raw: { openaiResponses: [reasoning, call] } },
    { role: "tool", results: [{ id: "call_1", name: "read_file", output: "contents" }] },
    { role: "user", text: "[niti: a note]" },
  ];
  const input = toInput(turns);
  expect(input[1]).toMatchObject({ type: "reasoning", encrypted_content: "gAAA…" });
  expect(input[2]).toMatchObject({ type: "function_call", call_id: "call_1", name: "read_file" });
  expect(input[3]).toEqual({ type: "function_call_output", call_id: "call_1", output: "contents" });
  expect(input[4]).toEqual({ role: "user", content: "[niti: a note]" });
});

test("a call the loop didn't run is left out of the replay; a turn from elsewhere goes as plain items", () => {
  const second = { ...call, id: "fc_2", call_id: "call_2" };
  const input = toInput([
    { role: "user", text: "go" },
    { role: "assistant", text: "", toolCalls: [{ id: "call_1", name: "read_file", input: {} }], raw: { openaiResponses: [reasoning, call, second] } },
    { role: "tool", results: [{ id: "call_1", name: "read_file", output: "x" }] },
    { role: "assistant", text: "earlier, on another model", toolCalls: [{ id: "c9", name: "shell", input: { command: "ls" } }] },
  ]);
  expect(input.some((i) => (i as { call_id?: string }).call_id === "call_2")).toBe(false);
  expect(input.slice(-2)).toEqual([
    { role: "assistant", content: "earlier, on another model" },
    { type: "function_call", call_id: "c9", name: "shell", arguments: '{"command":"ls"}' },
  ]);
});

test("text comes from message items; a reply cut off at max_output_tokens says so", async () => {
  const p = new OpenAIResponsesProvider("gpt-6.2-sol", "k");
  withStub(p, response([reasoning, { type: "message", role: "assistant", content: [{ type: "output_text", text: "Done." }] }], { status: "incomplete", incomplete_details: { reason: "max_output_tokens" } }));
  const out = await p.send("S", [{ role: "user", text: "hi" }], []);
  expect(out.text).toBe("Done.");
  expect(out.truncated).toBe(true);
  expect(out.raw).toEqual({ openaiResponses: [reasoning, { type: "message", role: "assistant", content: [{ type: "output_text", text: "Done." }] }] });
});

test("a JSON ask and an 'off' reasoning level go in the Responses shape", async () => {
  const p = new OpenAIResponsesProvider("gpt-6.1-sol", "k", undefined, "off");
  const seen = withStub(p, response([]));
  await p.send("S", [{ role: "user", text: "plan" }], [], undefined, undefined, true, "json");
  expect(seen.params.text).toEqual({ format: { type: "json_object" } });
  expect(seen.params.reasoning).toEqual({ effort: "low" }); // GPT-6.x refuses none and minimal
  expect("tools" in seen.params).toBe(false);
});

test("streaming shows the text as it comes and reads the reply from the completed event", async () => {
  const p = new OpenAIResponsesProvider("gpt-6.1-sol", "k");
  const final = response([{ type: "message", role: "assistant", content: [{ type: "output_text", text: "Hello there" }] }]);
  (p as unknown as { client: unknown }).client = {
    responses: {
      create: async () =>
        (async function* () {
          yield { type: "response.output_text.delta", delta: "Hello" };
          yield { type: "response.output_text.delta", delta: " there" };
          yield { type: "response.completed", response: final };
        })(),
    },
  };
  let live = "";
  const out = await p.send("S", [{ role: "user", text: "hi" }], [], (d) => (live += d));
  expect(live).toBe("Hello there");
  expect(out.text).toBe("Hello there");
});

test("the openai and xai providers use the Responses API; a proxy on a custom baseURL keeps Chat Completions", async () => {
  // A throwaway auth file: never the real keychain or ~/.config/niti (CLAUDE.md rule 5).
  const { mkdtempSync, writeFileSync } = await import("node:fs");
  const { join } = await import("node:path");
  const { tmpdir } = await import("node:os");
  const file = join(mkdtempSync(join(tmpdir(), "niti-auth-")), "auth.json");
  writeFileSync(file, JSON.stringify({ credentials: [{ provider: "openai", type: "api", key: "sk-test" }] }));
  const before = process.env.NITI_AUTH_FILE;
  process.env.NITI_AUTH_FILE = file;
  try {
    const { makeProvider } = await import("./factory.ts");
    const { OpenAIProvider } = await import("./openai.ts");
    expect(makeProvider({ id: "a", provider: "openai", model: "gpt-6.1-sol", role: "r", systemPrompt: "s" })).toBeInstanceOf(OpenAIResponsesProvider);
    expect(makeProvider({ id: "a", provider: "openai", model: "gpt-6.1-sol", role: "r", systemPrompt: "s", baseURL: "https://proxy.example/v1" })).toBeInstanceOf(OpenAIProvider);
    // Grok too: xAI recommends Responses, where its reasoning carries across turns.
    writeFileSync(file, JSON.stringify({ credentials: [{ provider: "xai", type: "api", key: "xai-test" }] }));
    expect(makeProvider({ id: "a", provider: "xai", model: "grok-4.7", role: "r", systemPrompt: "s" })).toBeInstanceOf(OpenAIResponsesProvider);
  } finally {
    if (before === undefined) delete process.env.NITI_AUTH_FILE;
    else process.env.NITI_AUTH_FILE = before;
  }
});
