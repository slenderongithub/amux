// A throwaway project wired to the repo's fake model (scripts/e2e/fakellm.ts): what the smoke, tour,
// demo and live checks (tests/live.rs) run the app against. No network, no cost. It holds the
// desktop's copy of the test isolation env (CLAUDE.md rule 5), beside scripts/e2e/*.
//   bun scripts/fixture.ts   → one JSON line {project, state, env}, then waits for stdin to close
import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { installZoo } from "../../scripts/e2e/fakezoo";

export const REPO = join(import.meta.dir, "../..");

interface Fixture {
  project: string;
  state: string;
  llmPort: number;
  zoo: string[]; // two local models installed from the fake zoo, which don't fit in memory together
  env: Record<string, string>;
  stop(): void;
}

export async function fixture(opts: { agents?: string[] } = {}): Promise<Fixture> {
  const project = realpathSync(mkdtempSync(join(tmpdir(), "niti-desktop-")));
  const state = realpathSync(mkdtempSync(join(tmpdir(), "niti-desktop-state-")));
  const llmPort = 48600 + Math.floor(Math.random() * 800);
  mkdirSync(join(project, "src"));
  const found = join(state, "found", "lmstudio-community", "Tiny-Coder-7B-Instruct-MLX-4bit");
  mkdirSync(found, { recursive: true });
  writeFileSync(join(found, "config.json"), JSON.stringify({ model_type: "qwen2", max_position_embeddings: 32768 }));
  writeFileSync(join(found, "tokenizer_config.json"), JSON.stringify({ chat_template: "{% if tools %}<tool_call>{% endif %}" }));
  writeFileSync(join(found, "model.safetensors"), "weights");
  // Two local models (scripts/e2e/fakezoo.ts), on the scripted llama-server: a local team can run.
  const zoo = [installZoo(join(state, "local-models"), "native", "gguf"), installZoo(join(state, "local-models"), "jsonline", "gguf")];
  mkdirSync(join(project, ".niti"));
  writeFileSync(join(project, "src/a.ts"), 'import { b } from "./b";\nexport const a = b + 1;\n');
  writeFileSync(join(project, "src/b.ts"), "export const b = 1;\n");
  writeFileSync(join(project, "README.md"), "# fixture\n");
  const tools = ["read_file", "write_file", "edit", "shell", "list_dir", "grep", "glob"];
  const ids = opts.agents ?? ["backend", "frontend"];
  writeFileSync(
    join(project, ".niti/agents.yaml"),
    `agents:\n` +
      ids
        .map((id, i) => `  - id: ${id}\n    provider: custom\n    model: fake\n    role: ${id}\n    baseURL: http://127.0.0.1:${llmPort}/v1\n    systemPrompt: You build ${id}.\n${i === 0 ? "    lead: true\n" : ""}    allowedTools: [${tools.join(", ")}]`)
        .join("\n") +
      "\nverify: false\n",
  );
  // A git repo, so /graph and /files take the same path they do in a real project.
  Bun.spawnSync(["git", "init", "-q"], { cwd: project });
  Bun.spawnSync(["git", "add", "-A"], { cwd: project });
  const llm = Bun.spawn(["bun", join(REPO, "scripts/e2e/fakellm.ts"), String(llmPort), state], { stdout: "ignore", stderr: "ignore" });
  // Wait for the fake model to listen.
  for (let i = 0; i < 50; i++) {
    try {
      await fetch(`http://127.0.0.1:${llmPort}/v1/models`);
      break;
    } catch {
      await Bun.sleep(100);
    }
  }
  const env: Record<string, string> = {
    NITI_AUTH_FILE: join(state, "auth.json"),
    NITI_TRUST_FILE: join(state, "trust.json"),
    NITI_REMOTE_FILE: join(state, "remote.json"), // a test core must never dial a real relay
    // The core refreshes model lists from models.dev; the checks stay offline, like scripts/e2e.
    NITI_OFFLINE: "1",
    NITI_MODELS_FILE: join(state, "models.json"),
    NITI_VERSION_FILE: join(state, "version.json"),
    NITI_LOCAL_MODELS_DIR: join(state, "local-models"), // a test core never fills the real models folder
    // The Models page browses fakellm's pocket Hugging Face, so the checks see real cards.
    NITI_HF_URL: `http://127.0.0.1:${llmPort}`,
    // "Found on this Mac" scans a fake LM Studio folder with one MLX model in it, never the real
    // one, and MLX models run on the scripted engine (scripts/e2e/fakemlx.ts).
    NITI_DISCOVER_DIRS: join(state, "found"),
    NITI_MLX_SERVER: join(REPO, "scripts/e2e/fakemlx.ts"),
    // GGUF models run on the scripted llama-server; on a 10 GB Mac the two 6 GB zoo models take
    // turns, and give way quickly (as in scripts/e2e/local-matrix.ts).
    NITI_LLAMA_SERVER: join(REPO, "scripts/e2e/fakellama.ts"),
    NITI_GPU_BUDGET: String(10 * 1024 ** 3),
    NITI_LOCAL_SWAP_GRACE_MS: "300",
  };
  return {
    project,
    state,
    llmPort,
    zoo,
    env,
    stop: () => {
      llm.kill();
    },
  };
}

// Run directly (tests/live.rs): print the fixture, keep the fake model up until stdin closes.
if (import.meta.main) {
  const fx = await fixture();
  console.log(JSON.stringify({ project: fx.project, state: fx.state, env: fx.env }));
  for await (const _ of Bun.stdin.stream()) {
    /* keep the fake model up until the test closes our stdin */
  }
  fx.stop();
  process.exit(0);
}
