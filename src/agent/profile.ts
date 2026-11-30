// How the harness talks to a model, by the kind of model it is. Frontier models in the cloud read a
// long prompt, juggle twenty tools, batch calls and hold a 100k-token conversation together; a 4–30B
// model on a laptop does none of that reliably. What other harnesses and the measurements say
// (Cline's compact prompt, Pi's four tools, BFCL and the tool-count studies, RULER on effective
// context, llama.cpp's own notes) comes down to: fewer words, fewer tools, one call at a time, compact
// early, catch malformed and repeated calls in the harness rather than hoping the model recovers.
//
// The standard profile is byte-for-byte what every agent got before profiles existed. Everything in
// the local one is a starting point, and the way to change it is scripts/eval with a local model
// (--provider local), not reasoning about what a small model probably needs.
import { CATALOG } from "../providers/catalog.ts";
import { getInstalled } from "../local/store.ts";
import { TOOL_GUIDANCE } from "../tools/tools.ts";
import type { RepoMapOptions } from "./repomap.ts";
import { familyOf } from "./steering.ts";

export type ProfileName = "standard" | "local";

export interface Profile {
  name: ProfileName;
  guidance: string; // appended to the system prompt after the project map
  instructionsMax: number; // characters of skills + AGENTS.md kept in the system prompt
  repoMap: RepoMapOptions & { hint: boolean }; // hint: the header mentions the repo_map tool
  warnRatio: number; // "context n% full" heads-up
  compactRatio: number; // auto-compact past this fraction of the window
  maxResultChars: number; // one tool result's ceiling, however much room is left
  charsPerToken: number; // what a tool result is assumed to cost when sized to the room left
  maskHighWater: number; // characters of old tool output before a masking pass
  dropTools: string[]; // built-in tools left out of the list
  mcpBlanket: boolean; // whether `mcp` in allowedTools grants every MCP tool
  forks: boolean; // spawn_fork offered
  repeatGuard?: { nudge: number; stop: number }; // identical calls before a nudge / before stopping
  textToolCalls: boolean; // read a tool call the model wrote as text instead of through the API
  jsonAsks: boolean; // constrain planner / judge / integrate replies to JSON
  shellNetwork: boolean; // sandboxed shell may reach the internet without a person approving the command
  // The local action protocol (agent.ts localTurn): every turn of a task is one tool call, a `finish`
  // tool is the only way to end it, a reply that isn't a call is retried with the call forced and
  // then withheld from the history. Small models answer "implement X" with prose, paste files into
  // the chat, and say "done" after a stub; this is the format that leaves them no room to.
  actionProtocol: boolean;
  // Turns a task may take when agents.yaml sets none. A local model makes one call a turn.
  maxTurns: number;
  // Language-server errors appended to a write's result, at most this many (feedback.ts); 0 = none.
  editDiagnostics: number;
  // `edit`s in a row to one file whose oldString didn't match before the model is told to rewrite
  // the file whole with write_file instead (feedback.ts). Unset: never.
  wholeFileAfterMisses?: number;
  // write_file over an existing file is refused until the agent has read it as it now is.
  readBeforeOverwrite: boolean;
  // write_file that would erase most of a large file is refused once (agent.ts): a small model that
  // can't make an edit land sometimes "rewrites" the file as a line or two.
  shrinkGuard: boolean;
  // shell takes a command line (pipes, &&, redirects), run by /bin/sh once every part of it parses
  // and passes the checks (tools/shell-line.ts). Off: the literal-argv shell, whose refusals of
  // shell syntax tell a small model to make one call per command.
  shellLines: boolean;
  // shell background: true starts a process and leaves it running, read with shell_output and
  // stopped with shell_kill or at the end of the task (tools/background.ts). Off locally: niti
  // starts and checks a local agent's servers itself (accept.ts).
  background: boolean;
}

export const STANDARD: Profile = {
  name: "standard",
  guidance: TOOL_GUIDANCE,
  instructionsMax: Infinity,
  repoMap: { hint: true },
  warnRatio: 0.85,
  compactRatio: 0.95,
  maxResultChars: 60_000,
  charsPerToken: 3,
  maskHighWater: 30_000,
  dropTools: [],
  mcpBlanket: true,
  forks: true,
  textToolCalls: false,
  jsonAsks: false,
  shellNetwork: true,
  actionProtocol: false,
  maxTurns: 30,
  editDiagnostics: 10,
  readBeforeOverwrite: true,
  shrinkGuard: false,
  shellLines: true,
  background: true,
};

// Short, imperative, one idea per line: the same conventions as TOOL_GUIDANCE (stay in the project,
// find before reading, read before editing, verify, never weaken a check), in a quarter of the words.
// No batching advice — llama-server runs one call per turn unless asked — and no forks.
export const LOCAL_GUIDANCE = `

Working habits:
- Stay inside the project. Use paths relative to it. Never use '..' or an absolute path unless the user named that path.
- Every reply is exactly one tool call. Do the work, don't describe it: to create a file, call 'write_file' with its complete content. Never paste a file into your reply.
- Find before you read: 'grep' finds where something is, 'glob' finds a file by name. Don't guess paths.
- Work on your task's files; don't explore .niti or beyond what the task needs.
- Don't start servers: niti starts and checks yours when you call finish.
- Read a file before you change it. To change part of a file use 'edit', copying oldString exactly from what 'read_file' showed, without the line numbers. Use 'write_file' only for a new file.
- Make one tool call at a time and look at its result before the next.
- Never edit, skip or delete a test or a check to make it pass. Fix the code instead.
- If the project has tests, run them with shell once your change is in, and fix what fails.
- When everything the task asks for is in the files, call 'finish' with one sentence on what you made. niti then runs its own checks and says what to fix.`;

export const LOCAL: Profile = {
  name: "local",
  guidance: LOCAL_GUIDANCE,
  instructionsMax: 6_000,
  repoMap: { maxFiles: 12, maxChars: 1_500, hint: false },
  // Small models degrade well before their window is full (RULER: most fall off long before the
  // advertised length), and compaction itself needs room to run.
  warnRatio: 0.65,
  compactRatio: 0.75,
  maxResultChars: 16_000,
  // Code read with line numbers is dense: Gemma 4 spent ~1.9 characters a token on it (each digit
  // of a line number is a token). Sized at 3, one read of a large file overflowed an 8k window.
  charsPerToken: 2,
  maskHighWater: 12_000,
  dropTools: ["list_dir", "repo_map", "hover"],
  mcpBlanket: false,
  forks: false,
  repeatGuard: { nudge: 3, stop: 5 },
  textToolCalls: true,
  jsonAsks: true,
  shellNetwork: false,
  actionProtocol: true,
  maxTurns: 60,
  // Fewer: each one is read in full by a model with a 16–32k window.
  editDiagnostics: 5,
  wholeFileAfterMisses: 2,
  // Off until a local eval says otherwise: a refused write costs a small model a whole turn, and
  // the action protocol already keeps it to its own files.
  readBeforeOverwrite: false,
  shrinkGuard: true,
  shellLines: false,
  background: false,
};

// The standard profile on a model this Mac serves. The scaffolding is the standard one; what follows
// from the runtime rather than the model's skill stays as the local profile has it: results sized
// at local tokenizers' rate on code, a call written as text still read, planner replies constrained
// to JSON by the engine's grammar, and no network for the sandboxed shell without asking.
export const STANDARD_ON_DEVICE: Profile = { ...STANDARD, charsPerToken: LOCAL.charsPerToken, textToolCalls: true, jsonAsks: true, shellNetwork: false };

// The local profile's scaffolding — a forced call every turn, acceptance checks that send the work
// back, briefs, one call at a time, short results — rescues a small model and costs a capable one
// calls and tokens it didn't need. Planning raised a 30B model's tool calls 474% for +11.6 points
// and saved a stronger one 30% at the same accuracy; completion gates cost frontier models 1.5–1.8×
// for little gain (Fan et al. 2026, "An Empirical Study of Harness Design for Coding Agents";
// Zhang et al. 2026, "Rethinking Verification in Agent Harnesses"). So a local model gets the local
// profile by what it is, not where it runs: at least this many parameters, and calling tools on its
// own in niti's model check, earns the standard one.
//
// Where the line is: measured on this Mac, gpt-oss-20b passed the same 15 of 18 hard tasks either
// way, and the local profile cost 19% fewer tokens a pass (60k against 72k): its short results and
// early compaction save more than its checks spend. In Fan et al. the scaffolding still lifted a 30B
// model 11.6 points, gave a 120B one nothing, and only cost a 550B one. So: 100B.
export const STRONG_LOCAL_PARAMS = 100e9;

export function strongLocal(model: string | undefined): boolean {
  const m = model ? getInstalled(model) : undefined;
  return !!m && (m.params ?? 0) >= STRONG_LOCAL_PARAMS && m.probe?.toolMode === "native" && m.probe.verdict === "ready";
}

// An explicit `profile:` wins. Otherwise a model served on this Mac — niti's own runtime, Ollama,
// LM Studio — gets the local profile unless it is strong (above). A `custom` endpoint stays standard
// even on a loopback address: it is as often a tunnel to a hosted 400B model as a small one, so it
// says `profile: local` itself.
export function profileFor(cfg: { provider: string; model?: string; profile?: ProfileName }): Profile {
  const onDevice = CATALOG[cfg.provider]?.category === "local";
  const name = cfg.profile ?? (onDevice && !strongLocal(cfg.model) ? "local" : "standard");
  if (name === "local") return LOCAL;
  return onDevice ? STANDARD_ON_DEVICE : STANDARD;
}

// Skills and project instructions, cut to the profile's budget with a pointer to the rest. A 30k
// AGENTS.md is a quarter of a cloud model's attention and most of a 16k local window.
export function capInstructions(text: string, max: number): string {
  if (text.length <= max) return text;
  const cut = text.lastIndexOf("\n", max);
  return `${text.slice(0, cut > max * 0.6 ? cut : max)}\n\n[… the project instructions continue in the file named above — read it with read_file when the task needs it]`;
}

// The edit tool an agent gets. An explicit `editFormat:` wins. Otherwise a GPT model in the cloud
// gets apply_patch, the format OpenAI trains it on ("we strongly recommend using our exact
// apply_patch implementation", the Codex prompting guide); everyone else the str_replace edit. A
// GPT model on this Mac (gpt-oss) keeps the local profile's edit until a local eval says otherwise.
export function editFormatFor(cfg: { provider: string; model: string; profile?: ProfileName; editFormat?: "hashline" | "patch" | "str_replace" }): "hashline" | "patch" | "str_replace" {
  if (cfg.editFormat) return cfg.editFormat;
  // On this Mac gpt-oss-20b passed 16/18 with apply_patch and 15/18 with str_replace, inside the
  // noise, at 17% more tokens: str_replace, whichever profile it gets.
  const onDevice = CATALOG[cfg.provider]?.category === "local";
  return !onDevice && profileFor(cfg).name === "standard" && familyOf(cfg.provider, cfg.model) === "openai" ? "patch" : "str_replace";
}
