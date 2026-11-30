import type { Provider } from "./provider.ts";
import type { AgentConfig } from "../agent/agent.ts";
import { AnthropicProvider } from "./anthropic.ts";
import { OpenAIProvider } from "./openai.ts";
import { OpenAIResponsesProvider } from "./openai-responses.ts";
import { GeminiProvider } from "./gemini.ts";
import { CATALOG, RETIRED_PROVIDERS, providerKeys, probeOllamaContext } from "./catalog.ts";
import { resolveApiKey, resolveBaseURL } from "../auth/auth-store.ts";
import { LocalProvider } from "../local/provider.ts";

export function makeProvider(cfg: AgentConfig): Provider {
  // Own-property lookup: a plain-object index signature also resolves "constructor", "toString"
  // and friends off the prototype chain, so those names passed the unknown-provider check and
  // reached the switch below as a truthy non-entry.
  const entry = Object.hasOwn(CATALOG, cfg.provider) ? CATALOG[cfg.provider] : undefined;
  if (!entry) {
    const retired = Object.hasOwn(RETIRED_PROVIDERS, cfg.provider) ? RETIRED_PROVIDERS[cfg.provider] : undefined;
    if (retired) throw new Error(`niti no longer offers '${cfg.provider}' — ${retired} (agent '${cfg.id}' in .niti/agents.yaml)`);
    throw new Error(`unknown provider '${cfg.provider}' (known: ${providerKeys().join(", ")})`);
  }
  // Models niti runs itself: no key, and the address is only known once the runtime loads it.
  if (entry.client === "local") return new LocalProvider(cfg.model, cfg.id, cfg.reasoning, cfg.maxOutput);
  let apiKey = resolveApiKey(cfg.provider); // typed auth store → keychain → env
  if (!apiKey && entry.keyOptional) apiKey = "local"; // Ollama/LM Studio/custom need no real key
  if (!apiKey) {
    throw new Error(`no API key for '${cfg.provider}'. Run: niti-core auth login ${cfg.provider} (or export ${entry.envVar})`);
  }
  const baseURL = cfg.baseURL ?? resolveBaseURL(cfg.provider) ?? entry.baseURL;
  // `custom` exists precisely to point at an arbitrary OpenAI-compatible endpoint. With no URL it
  // fell through to the SDK default and sent the literal string "local" to api.openai.com as a
  // bearer token — a confusing 401 from a vendor the user never chose.
  if (!baseURL && entry.keyOptional) {
    throw new Error(`provider '${cfg.provider}' needs a baseURL — set it on the agent in .niti/agents.yaml, or run: niti-core auth login ${cfg.provider}`);
  }
  switch (entry.client) {
    case "anthropic":
      return new AnthropicProvider(cfg.model, apiKey, baseURL, cfg.maxOutput, cfg.reasoning);
    case "gemini":
      return new GeminiProvider(cfg.model, apiKey, baseURL, cfg.reasoning, cfg.maxOutput);
    case "openai":
      // OpenAI's own models: the Responses API, the only one with tool calling on GPT-6 Astra and
      // GPT-6.1 Sol. A custom baseURL on the openai provider is a proxy that may speak only Chat
      // Completions, so it keeps that.
      if (cfg.provider === "openai" && !cfg.baseURL && !resolveBaseURL(cfg.provider)) {
        return new OpenAIResponsesProvider(cfg.model, apiKey, undefined, cfg.reasoning, { cacheKey: `niti-${cfg.id}`, maxOutput: cfg.maxOutput });
      }
      // xAI recommends its Responses API for Grok: Grok 4.7 returns its reasoning encrypted there,
      // to be passed back, and Chat Completions "has no field for" it, so each turn lost it.
      // https://docs.x.ai/developers/model-capabilities/text/reasoning
      if (cfg.provider === "xai") {
        return new OpenAIResponsesProvider(cfg.model, apiKey, baseURL, cfg.reasoning, { cacheKey: `niti-${cfg.id}`, maxOutput: cfg.maxOutput, vendor: "xai" });
      }
      if (cfg.provider === "ollama") void probeOllamaContext(cfg.model, baseURL);
      // cacheKey is per agent: one agent's calls share a system prompt + tool list, so they are the
      // requests OpenAI's prefix cache should route together.
      return new OpenAIProvider(cfg.model, apiKey, baseURL, undefined, cfg.reasoning, {
        vendor: cfg.provider,
        cacheKey: `niti-${cfg.id}`,
        maxOutput: cfg.maxOutput,
      });
  }
}
