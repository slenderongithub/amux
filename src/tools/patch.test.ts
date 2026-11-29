import { test, expect } from "bun:test";
import { mkdtempSync, readFileSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parsePatch, applyChunks, unwrapPatch, patchPaths, minimalEdit, PatchError, type Chunk } from "./patch.ts";
import { toolSpecs } from "./tools.ts";
import { Agent, type AgentConfig } from "../agent/agent.ts";
import { editFormatFor } from "../agent/profile.ts";
import { maskObservations } from "../agent/context.ts";
import { Bus } from "../events/bus.ts";
import type { Provider, Turn, ToolSpec } from "../providers/provider.ts";
import type { Approve } from "../approval.ts";

const P = (body: string) => `*** Begin Patch\n${body}\n*** End Patch`;
const update = (path: string, before: string, body: string) => {
  const op = parsePatch(P(`*** Update File: ${path}\n${body}`))[0]!;
  if (op.kind !== "update") throw new Error("not an update");
  return applyChunks(before, op.chunks, path);
};

test("parses add, delete, update with a move, several hunks and End of File", () => {
  const ops = parsePatch(P(["*** Add File: a.txt", "+one", "+two", "*** Delete File: old.txt", "*** Update File: src/x.py", "*** Move to: src/y.py", "@@ def f():", "-  return 1", "+  return 2", "@@", " tail", "+more", "*** End of File"].join("\n")));
  expect(ops[0]).toEqual({ kind: "add", path: "a.txt", content: "one\ntwo\n" });
  expect(ops[1]).toEqual({ kind: "delete", path: "old.txt" });
  const u = ops[2]!;
  expect(u.kind === "update" && u.moveTo).toBe("src/y.py");
  expect(u.kind === "update" && u.chunks.map((c: Chunk) => [c.anchor, c.oldLines, c.newLines, c.eof])).toEqual([
    ["def f():", ["  return 1"], ["  return 2"], false],
    [undefined, ["tail"], ["tail", "more"], true],
  ]);
});

test("refuses what isn't a patch, with a message saying what is wrong", () => {
  expect(() => parsePatch("--- a/x\n+++ b/x")).toThrow('must start with "*** Begin Patch"');
  expect(() => parsePatch(P("*** Add File: a\nno plus"))).toThrow('must start with "+"');
  expect(() => parsePatch(P("*** Update File: a\n*bad"))).toThrow('" ", "+" or "-"');
  expect(() => parsePatch(P("*** Frobnicate: a"))).toThrow("expected");
  expect(() => parsePatch(P(""))).toThrow("changes no files");
});

test("accepts the heredoc and fence wrappers, and a missing End Patch", () => {
  const body = "*** Begin Patch\n*** Add File: a\n+x\n*** End Patch";
  expect(unwrapPatch(`apply_patch <<'EOF'\n${body}\nEOF`)).toBe(body);
  expect(unwrapPatch("```diff\n" + body + "\n```")).toBe(body);
  expect(parsePatch("*** Begin Patch\n*** Add File: a\n+x")).toEqual([{ kind: "add", path: "a", content: "x\n" }]);
  expect(patchPaths(P("*** Update File: a\n*** Move to: b\n-x\n+y\n*** Delete File: c"))).toEqual(["a", "b", "c"]);
  expect(patchPaths("garbage")).toEqual([]);
});

test("a hunk is found by its context, and only after the @@ line it names", () => {
  const before = "def a():\n    return 1\n\ndef b():\n    return 1\n";
  expect(update("m.py", before, "@@ def b():\n-    return 1\n+    return 2")).toBe("def a():\n    return 1\n\ndef b():\n    return 2\n");
  expect(update("m.py", before, " def a():\n-    return 1\n+    return 0")).toStartWith("def a():\n    return 0\n");
});

test("whitespace and typographic punctuation don't stop a match; the file keeps its own text", () => {
  expect(update("a.js", "const s = 'it’s';  \nx();\n", " const s = 'it's';\n-x();\n+y();")).toBe("const s = 'it’s';  \ny();\n");
  expect(update("a.js", "\tif (x) {\n\t\tgo();\n\t}\n", "   if (x) {\n-    go();\n+\t\tstop();")).toBe("\tif (x) {\n\t\tstop();\n\t}\n");
});

test("several hunks apply bottom-up; pure additions go after the @@ line or at the end", () => {
  const before = "a\nb\nc\nd\n";
  expect(update("f", before, " a\n-b\n+B\n@@\n c\n-d\n+D")).toBe("a\nB\nc\nD\n");
  expect(update("f", before, "@@ b\n+inserted")).toBe("a\nb\ninserted\nc\nd\n");
  expect(update("f", before, "+e")).toBe("a\nb\nc\nd\ne\n");
});

test("End of File prefers the last occurrence; a missing hunk is an error naming its lines", () => {
  expect(update("f", "x\ny\nx\n", "-x\n+z\n*** End of File")).toBe("x\ny\nz\n");
  expect(() => update("f", "a\n", "-nope\n+x")).toThrow(PatchError);
  expect(() => update("f", "a\n", "-nope\n+x")).toThrow("these lines aren't in the file:\nnope");
  expect(() => update("f", "a\n", "@@ missing\n-a\n+b")).toThrow('couldn\'t find the line "missing"');
});

test("a GPT model in the cloud gets apply_patch in place of edit; others, and explicit choices, don't", () => {
  expect(editFormatFor({ provider: "openai", model: "gpt-5.1" })).toBe("patch");
  expect(editFormatFor({ provider: "openrouter", model: "openai/gpt-oss-120b" })).toBe("patch");
  expect(editFormatFor({ provider: "openai", model: "gpt-5.1", editFormat: "str_replace" })).toBe("str_replace");
  expect(editFormatFor({ provider: "anthropic", model: "claude-sonnet-4-5" })).toBe("str_replace");
  expect(editFormatFor({ provider: "local", model: "unsloth/gpt-oss-20b-GGUF:Q4_K_M" })).toBe("str_replace");
  expect(editFormatFor({ provider: "google", model: "gemini-flash-latest", editFormat: "patch" })).toBe("patch");
  const names = toolSpecs(["read_file", "edit", "write_file"], { patch: true }).map((t: ToolSpec) => t.name);
  expect(names).toEqual(["read_file", "apply_patch", "write_file"]);
});

// --- The agent runs a patch as ordinary edits and writes ---------------------------------------
const cfg: AgentConfig = { id: "a", provider: "openai", model: "gpt-5.1", role: "r", systemPrompt: "s", allowedTools: ["read_file", "edit", "write_file", "shell"] };

function run(root: string, calls: { name: string; input: Record<string, unknown> }[], extra: Partial<AgentConfig> = {}, approve?: Approve) {
  const seen: Turn[][] = [];
  const offered: string[][] = [];
  let n = 0;
  const provider: Provider = {
    async send(_s, turns, tools) {
      seen.push(structuredClone(turns));
      offered.push(tools.map((t) => t.name));
      const c = calls[n++];
      return c ? { text: "", toolCalls: [{ id: `c${n}`, ...c }] } : { text: "done", toolCalls: [] };
    },
  };
  const events: { type: string; path?: string }[] = [];
  const bus = new Bus();
  bus.subscribe((e) => events.push({ type: e.type, path: e.path }));
  return {
    done: new Agent({ ...cfg, ...extra }, provider, bus, { root, ...(approve ? { approve } : {}) }).run("go"),
    results: () => seen.at(-1)!.filter((t): t is Extract<Turn, { role: "tool" }> => t.role === "tool").map((t) => t.results[0]!.output),
    offered,
    events,
  };
}

test("a patch updates, adds, moves and deletes files through the agent, one file event each", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-patch-"));
  writeFileSync(join(root, "app.py"), "def greet():\n    print('Hi')\n");
  writeFileSync(join(root, "old.txt"), "bye\n");
  writeFileSync(join(root, "keep.py"), "x = 1\n");
  const patch = P(["*** Update File: app.py", "@@ def greet():", "-    print('Hi')", "+    print('Hello')", "*** Add File: notes/new.md", "+# New", "*** Update File: keep.py", "*** Move to: kept.py", "-x = 1", "+x = 2", "*** Delete File: old.txt"].join("\n"));
  const r = run(root, [{ name: "apply_patch", input: { input: patch } }]);
  await r.done;
  expect(r.offered[0]).toContain("apply_patch");
  expect(r.offered[0]).not.toContain("edit");
  expect(r.results()[0]).toBe("Success. Updated the following files:\nM app.py\nA notes/new.md\nR keep.py → kept.py\nD old.txt");
  expect(readFileSync(join(root, "app.py"), "utf8")).toBe("def greet():\n    print('Hello')\n");
  expect(readFileSync(join(root, "notes/new.md"), "utf8")).toBe("# New\n");
  expect(readFileSync(join(root, "kept.py"), "utf8")).toBe("x = 2\n");
  expect(existsSync(join(root, "keep.py"))).toBe(false);
  expect(existsSync(join(root, "old.txt"))).toBe(false);
  expect(r.events.filter((e) => e.type === "file_edit").map((e) => e.path)).toEqual(["app.py", "notes/new.md", "kept.py"]);
});

test("a hunk that doesn't apply fails the whole patch with nothing written", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-patch-"));
  writeFileSync(join(root, "a.txt"), "one\n");
  const r = run(root, [{ name: "apply_patch", input: { input: P("*** Add File: b.txt\n+new\n*** Update File: a.txt\n-two\n+three") } }]);
  await r.done;
  expect(r.results()[0]).toStartWith("error: apply_patch: a.txt: these lines aren't in the file:\ntwo");
  expect(existsSync(join(root, "b.txt"))).toBe(false);
  expect(readFileSync(join(root, "a.txt"), "utf8")).toBe("one\n");
});

test("a patch can't reach outside the project, add over a file, or update one that isn't there", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-patch-"));
  writeFileSync(join(root, "a.txt"), "one\n");
  const r = run(root, [
    { name: "apply_patch", input: { input: P("*** Update File: ../x.txt\n-a\n+b") } },
    { name: "apply_patch", input: { input: P("*** Add File: a.txt\n+x") } },
    { name: "apply_patch", input: { input: P("*** Update File: nope.txt\n-a\n+b") } },
    { name: "apply_patch", input: { input: "not a patch" } },
  ]);
  await r.done;
  const [outside, add, missing, garbage] = r.results();
  expect(outside).toContain("../x.txt is outside the project");
  expect(add).toContain('a.txt already exists. To change it, use "*** Update File: a.txt"');
  expect(missing).toContain('nope.txt doesn\'t exist. To create it, use "*** Add File: nope.txt"');
  expect(garbage).toContain('must start with "*** Begin Patch"');
});

test("the Codex habit of running apply_patch as a shell heredoc is applied as a patch", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-patch-"));
  writeFileSync(join(root, "a.txt"), "one\n");
  const r = run(root, [{ name: "shell", input: { command: `apply_patch <<'EOF'\n${P("*** Update File: a.txt\n-one\n+two")}\nEOF` } }]);
  await r.done;
  expect(r.results()[0]).toStartWith("Success.");
  expect(readFileSync(join(root, "a.txt"), "utf8")).toBe("two\n");
});

test("an agent without edit isn't offered apply_patch, and a call to it is refused as no tool it has", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-patch-"));
  const r = run(root, [{ name: "apply_patch", input: { input: P("*** Add File: a\n+x") } }], { allowedTools: ["read_file"] });
  await r.done;
  expect(r.offered[0]).not.toContain("apply_patch");
  expect(existsSync(join(root, "a"))).toBe(false);
});

test("a successful patch masks the reads it made stale", () => {
  const turns: Turn[] = [
    { role: "assistant", text: "", toolCalls: [{ id: "r", name: "read_file", input: { path: "a.txt" } }] },
    { role: "tool", results: [{ id: "r", name: "read_file", output: "x".repeat(2000) }] },
    { role: "assistant", text: "", toolCalls: [{ id: "p", name: "apply_patch", input: { input: P("*** Update File: a.txt\n-x\n+y") } }] },
    { role: "tool", results: [{ id: "p", name: "apply_patch", output: "Success. Updated the following files:\nM a.txt" }] },
  ];
  const { masked } = maskObservations(turns, { highWater: 100 });
  expect(masked).toBe(1);
  expect(turns[1]!.role === "tool" && turns[1]!.results[0]!.output).toStartWith("[Previous output masked");
});

test("each file of a patch is approved on its own; a refusal stops the rest and says what landed", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-patch-"));
  writeFileSync(join(root, "a.txt"), "one\n");
  writeFileSync(join(root, "b.txt"), "two\n");
  const asked: string[] = [];
  const approve: Approve = async (tool, input) => {
    asked.push(`${tool} ${input.path}`);
    return input.path !== "b.txt";
  };
  const r = run(root, [{ name: "apply_patch", input: { input: P("*** Update File: a.txt\n-one\n+ONE\n*** Update File: b.txt\n-two\n+TWO\n*** Add File: c.txt\n+three") } }], {}, approve);
  await r.done;
  expect(asked).toEqual(["edit a.txt", "edit b.txt"]);
  const out = r.results()[0]!;
  expect(out).toStartWith("Applied: M a.txt.\nerror: apply_patch stopped at M b.txt:");
  expect(out).toEndWith("Not applied: A c.txt.");
  expect(readFileSync(join(root, "a.txt"), "utf8")).toBe("ONE\n");
  expect(readFileSync(join(root, "b.txt"), "utf8")).toBe("two\n");
  expect(existsSync(join(root, "c.txt"))).toBe(false);
});

test("a patched file becomes the smallest unique edit, so the approval shows only what changes", () => {
  const before = Array.from({ length: 40 }, (_, i) => `line ${i + 1}`).join("\n") + "\n";
  const after = before.replace("line 20\n", "line twenty\n");
  expect(minimalEdit(before, after)).toEqual({ oldString: "line 20", newString: "line twenty" });
  // A changed line that repeats elsewhere is widened by context until it is unique.
  const rep = "x\na\ny\na\nz\n";
  const e = minimalEdit(rep, "x\na\ny\nb\nz\n");
  expect(rep.split(e.oldString).length).toBe(2);
  expect(rep.replace(e.oldString, e.newString)).toBe("x\na\ny\nb\nz\n");
  // A pure insertion carries a neighbour to anchor it; every shape round-trips.
  for (const [b, a] of [["a\nb\n", "a\nNEW\nb\n"], ["a\n", "a\nb\n"], ["a\nb\n", "b\n"], ["a\nb\n", "a\n"], ["a\nb\nc\n", "a\nc\n"], ["\n\n", "x\n\n"], ["a\n", ""], ["", "a\n"]]) {
    const m = minimalEdit(b!, a!);
    expect(b!.replace(m.oldString, m.newString)).toBe(a!);
  }
});
