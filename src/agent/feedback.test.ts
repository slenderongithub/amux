import { test, expect } from "bun:test";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { editDiagnostics, wholeFileHint, compileCheck, type DiagMemory } from "./feedback.ts";
import { Agent, type AgentConfig } from "./agent.ts";
import { Bus } from "../events/bus.ts";
import type { Provider, Turn } from "../providers/provider.ts";
import type { LspRegistry } from "../lsp/registry.ts";

type D = { line: number; column: number; severity: string; message: string };
const fakeLsp = (answers: D[][] | (() => D[])) => {
  let i = 0;
  return {
    clientFor: (p: string) =>
      p.endsWith(".ts") ? { diagnostics: async () => (typeof answers === "function" ? answers() : (answers[Math.min(i++, answers.length - 1)] ?? [])) } : undefined,
  } as unknown as LspRegistry;
};
const err = (line: number, message: string): D => ({ line, column: 1, severity: "error", message });

test("the first write reports the file's errors; warnings are left out", async () => {
  const mem: DiagMemory = new Map();
  const out = await editDiagnostics(fakeLsp([[err(3, "Cannot find name 'x'."), { line: 1, column: 1, severity: "warning", message: "unused" }]]), "/r/a.ts", "a.ts", mem, 10);
  expect(out).toContain("reports 1 error in a.ts");
  expect(out).toContain("a.ts:3:1 Cannot find name 'x'.");
  expect(out).not.toContain("unused");
});

test("a later write reports only errors that weren't there before, even when their lines moved", async () => {
  const mem: DiagMemory = new Map();
  const lsp = fakeLsp([[err(3, "old one")], [err(9, "old one"), err(4, "Type 'number' is not assignable to type 'string'.")]]);
  await editDiagnostics(lsp, "/r/a.ts", "a.ts", mem, 10);
  const out = await editDiagnostics(lsp, "/r/a.ts", "a.ts", mem, 10);
  expect(out).toContain("1 new error");
  expect(out).toContain("a.ts:4:1 Type 'number'");
  expect(out).not.toContain("old one");
});

test("nothing is said for a clean file, a file with no server, a failing server, or max 0", async () => {
  const mem: DiagMemory = new Map();
  expect(await editDiagnostics(fakeLsp([[]]), "/r/a.ts", "a.ts", mem, 10)).toBe("");
  expect(await editDiagnostics(fakeLsp([[err(1, "x")]]), "/r/a.md", "a.md", mem, 10)).toBe("");
  const broken = fakeLsp(() => {
    throw new Error("server died");
  });
  expect(await editDiagnostics(broken, "/r/b.ts", "b.ts", mem, 10)).toBe("");
  expect(await editDiagnostics(fakeLsp([[err(1, "x")]]), "/r/c.ts", "c.ts", mem, 0)).toBe("");
});

test("past the cap the rest are counted, not listed", async () => {
  const out = await editDiagnostics(fakeLsp([[err(1, "a"), err(2, "b"), err(3, "c")]]), "/r/a.ts", "a.ts", new Map(), 2);
  expect(out).toContain("reports 3 errors");
  expect(out).toContain("… and 1 more");
  expect(out).not.toContain("a.ts:3:1");
});

// The agent: a write's result carries the language server's errors.
const cfg: AgentConfig = { id: "a", provider: "anthropic", model: "x", role: "r", systemPrompt: "s", allowedTools: ["write_file", "edit", "read_file"] };

function scripted(calls: { name: string; input: Record<string, unknown> }[], seen: Turn[][]): Provider {
  let n = 0;
  return {
    async send(_s, turns) {
      seen.push(structuredClone(turns));
      const c = calls[n++];
      return c ? { text: "", toolCalls: [{ id: `c${n}`, ...c }] } : { text: "done", toolCalls: [] };
    },
  };
}
const lastResult = (seen: Turn[][]): string => {
  const t = seen.at(-1)!.at(-1)!;
  return t.role === "tool" ? t.results[0]!.output : "";
};

test("an agent's write comes back with the errors the language server found in it", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-fb-"));
  const seen: Turn[][] = [];
  const agent = new Agent(cfg, scripted([{ name: "write_file", input: { path: "a.ts", content: "const n: string = 1;\n" } }], seen), new Bus(), {
    root,
    lsp: fakeLsp([[err(1, "Type 'number' is not assignable to type 'string'.")]]),
  });
  await agent.run("write it");
  expect(lastResult(seen)).toStartWith("wrote a.ts");
  expect(lastResult(seen)).toContain("a.ts:1:1 Type 'number' is not assignable");
});

test("a local model is told to rewrite the file whole after its second edit that didn't match", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-fb-"));
  writeFileSync(join(root, "page.html"), "<h1>Hi</h1>\n");
  const miss = { name: "edit", input: { path: "page.html", oldString: "<h2>nope</h2>", newString: "x" } };
  const seen: Turn[][] = [];
  const local = { ...cfg, provider: "local", model: "m", profile: "local" as const };
  const agent = new Agent(local, scripted([miss, miss], seen), new Bus(), { root });
  await agent.run("change the heading").catch(() => undefined);
  const results = seen.flat().filter((t): t is Extract<Turn, { role: "tool" }> => t.role === "tool").map((t) => t.results[0]!.output);
  const edits = [...new Set(results.filter((o) => o.includes("oldString not found")))];
  expect(edits[0]).not.toContain("write_file with the complete new content");
  expect(edits[1]).toContain(wholeFileHint("page.html", 2).trim());
  expect(readFileSync(join(root, "page.html"), "utf8")).toBe("<h1>Hi</h1>\n");
});

test("a cloud model gets no whole-file hint: it reads the nearest lines and corrects the patch", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-fb-"));
  writeFileSync(join(root, "a.txt"), "hello\n");
  const miss = { name: "edit", input: { path: "a.txt", oldString: "nope", newString: "x" } };
  const seen: Turn[][] = [];
  await new Agent(cfg, scripted([miss, miss, miss], seen), new Bus(), { root }).run("edit");
  expect(JSON.stringify(seen)).not.toContain("Stop patching it");
});

// write_file over a file the agent hasn't seen as it now is (agent.ts `unseen`).
const results = (seen: Turn[][]): string[] =>
  seen.at(-1)!.filter((t): t is Extract<Turn, { role: "tool" }> => t.role === "tool").map((t) => t.results[0]!.output);

test("write_file over an existing file is refused until it is read, then goes through", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-fb-"));
  writeFileSync(join(root, "a.txt"), "keep me\n");
  const write = { name: "write_file", input: { path: "a.txt", content: "new\n" } };
  const seen: Turn[][] = [];
  await new Agent(cfg, scripted([write, { name: "read_file", input: { path: "a.txt" } }, write, { name: "write_file", input: { path: "b.txt", content: "fresh\n" } }], seen), new Bus(), { root }).run("go");
  const [refused, , wrote, created] = results(seen);
  expect(refused).toBe("error: a.txt already exists and you haven't read it — read_file it first, then write it. To change part of it, use edit.");
  expect(wrote).toStartWith("wrote a.txt");
  expect(created).toStartWith("wrote b.txt"); // a new file needs no read
  expect(readFileSync(join(root, "a.txt"), "utf8")).toBe("new\n");
});

test("a file changed on disk since the agent read it must be read again; its own writes don't count", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-fb-"));
  writeFileSync(join(root, "a.txt"), "one\n");
  const seen: Turn[][] = [];
  let n = 0;
  const provider: Provider = {
    async send(_s, turns) {
      seen.push(structuredClone(turns));
      n++;
      if (n === 1) return { text: "", toolCalls: [{ id: "r", name: "read_file", input: { path: "a.txt" } }] };
      if (n === 2) return { text: "", toolCalls: [{ id: "w1", name: "write_file", input: { path: "a.txt", content: "two\n" } }] };
      if (n === 3) {
        // Someone else edits it, later than the agent's write.
        await Bun.sleep(15);
        writeFileSync(join(root, "a.txt"), "theirs\n");
        return { text: "", toolCalls: [{ id: "w2", name: "write_file", input: { path: "a.txt", content: "three\n" } }] };
      }
      return { text: "done", toolCalls: [] };
    },
  };
  await new Agent(cfg, provider, new Bus(), { root }).run("go");
  const [, second, third] = results(seen);
  expect(second).toStartWith("wrote a.txt"); // its own write kept it current
  expect(third).toContain("a.txt has changed since you last read it — read_file it first again");
  expect(readFileSync(join(root, "a.txt"), "utf8")).toBe("theirs\n");
});

test("a local model's write_file is not held to it (off in the local profile)", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-fb-"));
  writeFileSync(join(root, "a.txt"), "old\n");
  const seen: Turn[][] = [];
  const local = { ...cfg, provider: "local", model: "m", profile: "local" as const };
  await new Agent(local, scripted([{ name: "write_file", input: { path: "a.txt", content: "new\n" } }], seen), new Bus(), { root }).run("go").catch(() => undefined);
  expect(readFileSync(join(root, "a.txt"), "utf8")).toBe("new\n");
});

test("without a language server, a JS or TS file that won't compile says so right after the write", async () => {
  expect(compileCheck("a.js", "export const f = (c) => { const t = 1; if (c) t = 2; return t; };\n")).toContain('a.js:1:47 Cannot assign to "t" because it is a constant');
  expect(compileCheck("b.ts", "let x: number = ;\n")).toContain("b.ts:1:");
  expect(compileCheck("c.tsx", "export const A = () => <div>{1}</div>;\n")).toBe("");
  expect(compileCheck("d.md", "const x = 1; x = 2;")).toBe(""); // not code niti compiles
  // A function declared twice: legal in a script, refused by Node in a module.
  expect(compileCheck("e.js", "export function g() {}\n\nfunction h() {}\nexport function g() {}\n")).toContain('e.js:4:1 "g" has already been declared (first at line 1)');
  expect(compileCheck("f.js", "function g() {}\nfunction g() {}\n")).toBe(""); // a script: legal
  expect(compileCheck("g.js", "export function g() {\n  function h() {}\n}\nfunction k() {\n  function h() {}\n}\n")).toBe(""); // nested, not top level
  expect(compileCheck("h.ts", "export function f(a: string): string;\nexport function f(a: number): number;\nexport function f(a: any) { return a; }\n")).toBe(""); // overloads
  const root = mkdtempSync(join(tmpdir(), "niti-fb-"));
  const seen: Turn[][] = [];
  await new Agent(cfg, scripted([{ name: "write_file", input: { path: "src/total.js", content: "export function total(c) {\n  const t = 10;\n  if (c) t = t * 0.9;\n  return t;\n}\n" } }], seen), new Bus(), { root }).run("go");
  expect(lastResult(seen)).toStartWith("wrote src/total.js");
  expect(lastResult(seen)).toContain("src/total.js won't compile");
  expect(lastResult(seen)).toContain("src/total.js:3:10");
});

test("a JS module importing a name its source doesn't export is caught, both ways, after the write", async () => {
  const { importCheck } = await import("./feedback.ts");
  const { mkdirSync } = await import("node:fs");
  const root = mkdtempSync(join(tmpdir(), "niti-fb-"));
  mkdirSync(join(root, "src/lib"), { recursive: true });
  writeFileSync(join(root, "src/store.js"), "export function getRecord(id) {}\nexport function allRecords() {}\n");
  writeFileSync(join(root, "src/service.js"), 'import { getRecord } from "./store.js";\nexport function sell() {}\nexport default 1;\n');
  // Gemma's mistake: the store's function imported from the service.
  const report = 'import { getRecord, sell as s } from "./service.js";\nimport svc from "./service.js";\n';
  const out = importCheck(root, "src/report.js", report);
  expect(out).toContain("src/report.js imports getRecord from ./service.js, which exports default, sell");
  expect(out).not.toContain("imports sell");
  // The other way: an edit that renames an export others still import.
  writeFileSync(join(root, "src/report.js"), 'import { sell } from "./service.js";\n');
  const renamed = importCheck(root, "src/service.js", 'export function sellItem() {}\n');
  expect(renamed).toContain("src/report.js imports sell from src/service.js, which now exports sellItem");
  // Clean, and the cases it can't know: a re-export followed, CommonJS, TypeScript, a missing file.
  writeFileSync(join(root, "src/lib/index.js"), 'export * from "../store.js";\n');
  expect(importCheck(root, "src/a.js", 'import { allRecords } from "./lib/index.js";\nimport { sell } from "./service.js";\n')).toBe("");
  expect(importCheck(root, "src/b.js", 'import { nope } from "./lib/index.js";\n')).toContain("imports nope from ./lib/index.js");
  writeFileSync(join(root, "src/cjs.js"), "module.exports = { x: 1 };\n");
  expect(importCheck(root, "src/c.js", 'import { x } from "./cjs.js";\n')).toBe("");
  expect(importCheck(root, "src/d.ts", 'import { nope } from "./store.js";\n')).toBe("");
  expect(importCheck(root, "src/e.js", 'import { nope } from "./gone.js";\nimport { y } from "pkg";\n')).toBe("");
});

test("an agent's write that imports a missing name is told so in the write's result", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-fb-"));
  writeFileSync(join(root, "store.js"), "export function getRecord() {}\n");
  writeFileSync(join(root, "service.js"), "export function sell() {}\n");
  const seen: Turn[][] = [];
  await new Agent(cfg, scripted([{ name: "write_file", input: { path: "report.js", content: 'import { getRecord } from "./service.js";\nexport const r = 1;\n' } }], seen), new Bus(), { root }).run("go");
  expect(lastResult(seen)).toStartWith("wrote report.js");
  expect(lastResult(seen)).toContain("report.js imports getRecord from ./service.js, which exports sell");
});

test("an import of a path that doesn't exist names the file of that name elsewhere, with the path to it", async () => {
  const { importCheck } = await import("./feedback.ts");
  const { mkdirSync } = await import("node:fs");
  const root = mkdtempSync(join(tmpdir(), "niti-fb-"));
  mkdirSync(join(root, "src"), { recursive: true });
  writeFileSync(join(root, "src/duration.js"), "export function parseDuration() {}\n");
  const out = importCheck(root, "test.js", 'import { parseDuration } from "./duration.js";\n');
  expect(out).toContain("test.js imports ./duration.js, which doesn't exist — src/duration.js does");
  expect(out).toContain('"./src/duration.js"');
  // Nothing of that name anywhere: likely about to be written, so nothing is said.
  expect(importCheck(root, "test.js", 'import { x } from "./later.js";\n')).toBe("");
});

test("a binding read in its own declaration is caught after the write: it always throws", () => {
  const svc = 'export function available(id) { return 1; }\nexport function reserve(id, n) {\n  const available = available(id);\n  return available - n;\n}\n';
  expect(compileCheck("src/service.js", svc)).toContain('src/service.js:3:1 "available" is read in its own declaration');
  // Not the same: a property, a recursive function, another name, a later use.
  expect(compileCheck("a.js", "const available = item.available;\n")).toBe("");
  expect(compileCheck("b.js", "const walk = (n) => (n ? walk(n - 1) : 0);\n")).toBe("");
  expect(compileCheck("c.js", "const availableNow = available(id);\n")).toBe("");
  expect(compileCheck("d.ts", "let total = 0;\ntotal = total + 1;\n")).toBe("");
});
