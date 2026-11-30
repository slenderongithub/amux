import { test, expect } from "bun:test";
import { mkdtempSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { ggufMetadata } from "./discover.ts";
import { fitModel, kvBytes, kvBytesPerToken } from "./fit.ts";

// A GGUF header with these keys and no tensors. Values: number → u32, boolean → bool, string,
// or an array of numbers (u32) / booleans / strings.
function gguf(keys: Record<string, number | boolean | string | (number | boolean | string)[]>): string {
  const parts: Buffer[] = [];
  const u32 = (n: number) => {
    const b = Buffer.alloc(4);
    b.writeUInt32LE(n);
    return b;
  };
  const u64 = (n: number) => {
    const b = Buffer.alloc(8);
    b.writeBigUInt64LE(BigInt(n));
    return b;
  };
  const str = (s: string) => Buffer.concat([u64(Buffer.byteLength(s)), Buffer.from(s)]);
  const typed = (v: number | boolean | string): [number, Buffer] => (typeof v === "string" ? [8, str(v)] : typeof v === "boolean" ? [7, Buffer.from([v ? 1 : 0])] : [4, u32(v)]);
  parts.push(Buffer.from("GGUF"), u32(3), u64(0), u64(Object.keys(keys).length));
  for (const [k, v] of Object.entries(keys)) {
    parts.push(str(k));
    if (Array.isArray(v)) {
      const items = v.map(typed);
      parts.push(u32(9), u32(items[0]![0]), u64(items.length), ...items.map(([, b]) => b));
    } else {
      const [t, b] = typed(v);
      parts.push(u32(t), b);
    }
  }
  const file = join(mkdtempSync(join(tmpdir(), "niti-kv-")), "m.gguf");
  writeFileSync(file, Buffer.concat([...parts, Buffer.alloc(64)]));
  return file;
}

// Gemma 4 12B's header, as its GGUF has it: five sliding-window layers to each global one.
const GEMMA = {
  "general.architecture": "gemma4",
  "tokenizer.ggml.tokens": ["<pad>", "<eos>", "a"],
  "gemma4.block_count": 48,
  "gemma4.embedding_length": 3840,
  "gemma4.attention.head_count": 16,
  "gemma4.attention.head_count_kv": Array.from({ length: 48 }, (_, i) => (i % 6 === 5 ? 1 : 8)),
  "gemma4.attention.key_length": 512,
  "gemma4.attention.value_length": 512,
  "gemma4.attention.sliding_window": 1024,
  "gemma4.attention.sliding_window_pattern": Array.from({ length: 48 }, (_, i) => i % 6 !== 5),
  "gemma4.attention.key_length_swa": 256,
  "gemma4.attention.value_length_swa": 256,
};

test("the attention shape is read from a GGUF header, per-layer arrays included", () => {
  const meta = ggufMetadata(gguf(GEMMA));
  expect(meta.architecture).toBe("gemma4");
  expect(meta.blockCount).toBe(48);
  expect(meta.kv?.headsKv.slice(0, 6)).toEqual([8, 8, 8, 8, 8, 1]);
  expect(meta.kv?.swa?.filter(Boolean).length).toBe(40);
  expect(meta.kv).toMatchObject({ key: 512, value: 512, keySwa: 256, valueSwa: 256, window: 1024 });
});

test("a sliding-window layer holds its window, not the whole context", () => {
  const kv = ggufMetadata(gguf(GEMMA)).kv!;
  // 8 global layers × 1 head × (512 + 512) × 2 bytes per token, plus 40 sliding layers × 8 heads ×
  // (256 + 256) × 2 bytes × (1024 + a 512 batch) tokens.
  const global = 8 * 1 * 1024 * 2;
  const sliding = 40 * 8 * 512 * 2 * (1024 + 512);
  expect(kvBytes(kv, 32_768, 1)).toBe(global * 32_768 + sliding);
  expect(kvBytes(kv, 32_768, 2)).toBe(2 * (global * 32_768 + sliding));
  expect(kvBytes(kv, 32_768, 1)).toBeLessThan(kvBytesPerToken(12e9) * 32_768 / 4); // the estimate was ~4.7×
  // On a 16 GB Mac (11.5 GB for the GPU) the estimate left Gemma 4 12B 8k; its real cache fits 32k.
  const dev = { gpuBudget: 11.51e9 };
  const base = { params: 11.95e9, fileBytes: 7.12e9, quant: "Q4_K_M", contextLength: 262_144, slots: 1 };
  expect(fitModel(base, dev).ctx).toBe(8_192);
  expect(fitModel({ ...base, kv }, dev)).toMatchObject({ ctx: 32_768, tier: "runs-well" });
});

test("a hybrid model's linear-attention layers hold a small fixed state, not a KV cache", () => {
  const kv = ggufMetadata(
    gguf({
      "general.architecture": "qwen35",
      "qwen35.block_count": 32,
      "qwen35.attention.head_count": 16,
      "qwen35.attention.head_count_kv": 4,
      "qwen35.attention.key_length": 256,
      "qwen35.attention.value_length": 256,
      "qwen35.full_attention_interval": 4,
      "qwen35.ssm.inner_size": 4096,
      "qwen35.ssm.state_size": 128,
      "qwen35.ssm.conv_kernel": 4,
    }),
  ).kv!;
  expect(kv.fullEvery).toBe(4);
  const attention = 8 * 4 * 512 * 2; // layers 3, 7, … 31
  const state = 24 * 4096 * (128 + 4) * 4 * 2;
  expect(kvBytes(kv, 32_768, 1)).toBe(attention * 32_768 + state);
});

test("an ordinary model counts every layer at full length; a header without the shape falls back to the estimate", () => {
  const kv = ggufMetadata(gguf({ "general.architecture": "llama", "llama.block_count": 32, "llama.embedding_length": 4096, "llama.attention.head_count": 32, "llama.attention.head_count_kv": 8 })).kv!;
  expect(kv).toMatchObject({ key: 128, value: 128, headsKv: [8] }); // widths from embedding / heads
  expect(kvBytes(kv, 8_192, 1)).toBe(32 * 8 * 256 * 2 * 8_192); // Llama-3-8B: 128 KB a token
  // A window with no per-layer pattern says nothing about which layers slide: all counted in full.
  const mistral = ggufMetadata(gguf({ "general.architecture": "llama", "llama.block_count": 32, "llama.attention.head_count": 32, "llama.attention.head_count_kv": 8, "llama.attention.key_length": 128, "llama.attention.value_length": 128, "llama.attention.sliding_window": 4096 })).kv!;
  expect(mistral.window).toBeUndefined();
  expect(ggufMetadata(gguf({ "general.architecture": "x", "x.block_count": 4 })).kv).toBeUndefined();
});
