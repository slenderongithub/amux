// OpenAI's own models, and xAI's Grok, through the Responses API. Chat Completions has no function calling for
// GPT-6 Astra or GPT-6.1 Sol ("Tool calling requires the Responses API"), the models niti's OpenAI
// agents default to, and OpenAI says reasoning models do better on Responses: their reasoning
// carries from one call to the next as encrypted items, where Chat Completions drops it.
// https://developers.openai.com/api/docs/guides/reasoning
//
// Stateless: `store: false`, and every request carries the whole history. Each reply's `output`
// array — reasoning items with their `encrypted_content`, function calls, messages — is kept on the
// assistant turn and replayed as it came, in order, which is how OpenAI says to keep reasoning
// without stored responses. Turns from anywhere else (another provider, a compaction summary) go as
// plain messages and function-call items.
import OpenAI from "openai";
import { toResponseInputItems } from "openai/lib/responses/ResponseInputItems";
import type { Provider, Turn, ToolSpec, ToolCall, ProviderReply, OnDelta, RateLimit, Reasoning, Usage } from "./provider.ts";
import { rateLimitFetch } from "./provider.ts";
import { parseToolArgs } from "../agent/toolcalls.ts";
import { reasoningEffort } from "./openai.ts";

type Item = OpenAI.Responses.ResponseInputItem;
type Output = OpenAI.Responses.ResponseOutputItem;

// What a reply's `output` was, kept on its assistant turn for the next request.
interface ResponsesRaw {
  openaiResponses: Output[];
}

function outputOf(raw: unknown): Output[] | undefined {
  const o = (raw as Partial<ResponsesRaw> | undefined)?.openaiResponses;
  return Array.isArray(o) ? o : undefined;
}

export interface ResponsesOptions {
  cacheKey?: string; // prompt_cache_key: one agent's requests share a prefix, so they share a cache
  maxOutput?: number;
  vendor?: "openai" | "xai"; // whose levels reasoning maps to (openai.ts reasoningEffort)
}

export function toInput(turns: Turn[]): Item[] {
  const input: Item[] = [];
  for (const t of turns) {
    if (t.role === "user") {
      input.push({ role: "user", content: t.text });
    } else if (t.role === "tool") {
      for (const r of t.results) input.push({ type: "function_call_output", call_id: r.id, output: r.output });
    } else {
      const out = outputOf(t.raw);
      if (out) {
        // Replayed as returned — except a call niti didn't run (the loop can drop one), whose
        // missing output would be refused.
        const kept = new Set(t.toolCalls.map((c) => c.id));
        input.push(...toResponseInputItems(out.filter((i) => i.type !== "function_call" || kept.has(i.call_id))));
        continue;
      }
      if (t.text) input.push({ role: "assistant", content: t.text });
      for (const c of t.toolCalls) input.push({ type: "function_call", call_id: c.id, name: c.name, arguments: JSON.stringify(c.input) });
    }
  }
  return input;
}

export function fromResponse(res: OpenAI.Responses.Response): Omit<ProviderReply, "rateLimit"> {
  let text = "";
  const toolCalls: ToolCall[] = [];
  for (const item of res.output ?? []) {
    if (item.type === "message") {
      for (const part of item.content) if (part.type === "output_text") text += part.text;
    } else if (item.type === "function_call") {
      const { input, error } = parseToolArgs(item.arguments);
      toolCalls.push({ id: item.call_id, name: item.name, input, ...(error ? { parseError: error } : {}) });
    }
  }
  const u = res.usage;
  const usage: Usage | undefined = u
    ? {
        inputTokens: u.input_tokens ?? 0,
        outputTokens: u.output_tokens ?? 0,
        cacheReadTokens: u.input_tokens_details?.cached_tokens ?? undefined,
        reasoningTokens: u.output_tokens_details?.reasoning_tokens || undefined,
      }
    : undefined;
  const truncated = res.status === "incomplete" && res.incomplete_details?.reason === "max_output_tokens";
  return { text, toolCalls, usage, truncated, ...(res.output?.length ? { raw: { openaiResponses: res.output } satisfies ResponsesRaw } : {}) };
}

export class OpenAIResponsesProvider implements Provider {
  private client: OpenAI;
  private lastRateLimit?: RateLimit;

  constructor(
    private model: string,
    apiKey?: string,
    baseURL?: string,
    private reasoning?: Reasoning,
    private opts: ResponsesOptions = {},
  ) {
    this.client = new OpenAI({
      ...(apiKey ? { apiKey } : {}),
      ...(baseURL ? { baseURL } : {}),
      fetch: rateLimitFetch("openai", (rl) => (this.lastRateLimit = rl)),
    });
  }

  async send(sysPrompt: string, turns: Turn[], tools: ToolSpec[], onDelta?: OnDelta, signal?: AbortSignal, thinking = true, format?: "json"): Promise<ProviderReply> {
    const effort = (reasoningEffort(thinking ? this.reasoning : undefined, this.opts.vendor ?? "openai", this.model) as { reasoning_effort?: string }).reasoning_effort;
    const params: OpenAI.Responses.ResponseCreateParamsNonStreaming = {
      model: this.model,
      instructions: sysPrompt,
      input: toInput(turns),
      store: false,
      // Returned by default without storage; still asked for, for models that predate that.
      include: ["reasoning.encrypted_content"],
      ...(effort ? { reasoning: { effort: effort as OpenAI.ReasoningEffort } } : {}),
      ...(this.opts.cacheKey ? { prompt_cache_key: this.opts.cacheKey } : {}),
      ...(this.opts.maxOutput ? { max_output_tokens: this.opts.maxOutput } : {}),
      ...(format === "json" ? { text: { format: { type: "json_object" } } } : {}),
      ...(tools.length ? { tools: tools.map((t) => ({ type: "function" as const, name: t.name, description: t.description, parameters: t.parameters as Record<string, unknown>, strict: false })) } : {}),
    };
    if (!onDelta) {
      const res = await this.client.responses.create(params, { signal });
      return { ...fromResponse(res), rateLimit: this.lastRateLimit };
    }
    const stream = await this.client.responses.create({ ...params, stream: true }, { signal });
    let final: OpenAI.Responses.Response | undefined;
    for await (const ev of stream) {
      if (ev.type === "response.output_text.delta") onDelta(ev.delta);
      else if (ev.type === "response.completed" || ev.type === "response.incomplete") final = ev.response;
      else if (ev.type === "response.failed") throw new Error(ev.response.error?.message ?? "the response failed");
      else if (ev.type === "error") throw new Error(ev.message);
    }
    if (!final) throw new Error("the response stream ended without a response");
    return { ...fromResponse(final), rateLimit: this.lastRateLimit };
  }
}
