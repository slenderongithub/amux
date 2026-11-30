// What a write tells the model beyond "wrote x": the errors the language server finds in the file
// right after the change. OpenCode appends them to every edit's result, and Claude Code shows them
// under the edit once a language server is installed. A type error or a missing import the edit
// introduced is seen on the same turn, not several turns later when the build runs (or never, for
// an agent that stops first). It costs no prompt tokens when the edit is clean.
//
// Only errors: warnings and hints on every edit are noise a model will try to "fix". Only what is
// new: a file that already had three errors before the agent touched it would otherwise repeat
// them under every edit, and the model would start fixing code the task never asked it to touch.
import { existsSync, readFileSync, statSync } from "node:fs";
import { posix } from "node:path";
import type { LspRegistry } from "../lsp/registry.ts";
import { projectFiles } from "./accept.ts";

type Diag = { line: number; column: number; severity: string; message: string };

// The errors last reported for each file this run wrote, as their messages. Messages, not
// positions: an edit above an error moves its line, and that error is not new.
export type DiagMemory = Map<string, string[]>;

// "" when there is nothing to say: no server for the file, no errors, nothing new, or the server
// failed. A broken language server must never turn a good write into a failed tool call.
export async function editDiagnostics(lsp: Pick<LspRegistry, "clientFor">, abs: string, rel: string, memory: DiagMemory, max: number): Promise<string> {
  if (max <= 0) return "";
  const client = lsp.clientFor(abs);
  if (!client) return "";
  let diags: Diag[];
  try {
    diags = await client.diagnostics(abs);
  } catch {
    return "";
  }
  const errors = diags.filter((d) => d.severity === "error");
  const before = memory.get(rel);
  memory.set(rel, errors.map((e) => e.message));
  // The first write to a file has no "before": every error in it is reported once, since the model
  // is about to work in this file and an error it didn't cause still shapes what it should write.
  const fresh = before ? newOnly(errors, before) : errors;
  if (fresh.length === 0) return "";
  const shown = fresh.slice(0, max).map((d) => `${rel}:${d.line}:${d.column} ${d.message.split("\n")[0]}`);
  const more = fresh.length > max ? `\n… and ${fresh.length - max} more` : "";
  const what = before ? `new error${fresh.length === 1 ? "" : "s"}` : `error${fresh.length === 1 ? "" : "s"}`;
  return `\n\n[niti: the language server reports ${fresh.length} ${what} in ${rel} after this change. Fix ${fresh.length === 1 ? "it" : "them"} before you move on:\n${shown.join("\n")}${more}]`;
}

// The errors whose message occurs more often now than before: a multiset difference, so a second
// copy of an error that was already there once still counts as new.
function newOnly(errors: Diag[], before: string[]): Diag[] {
  const left = new Map<string, number>();
  for (const m of before) left.set(m, (left.get(m) ?? 0) + 1);
  return errors.filter((e) => {
    const n = left.get(e.message) ?? 0;
    if (n > 0) {
      left.set(e.message, n - 1);
      return false;
    }
    return true;
  });
}

// Said under a local model's second `edit` to the same file that didn't match. Small models write a
// whole file far more reliably than an exact patch of one (aider's edit-format A/B: qwen3-coder 30B
// 0/100 on diffs, 100/100 on whole files; Local Quench picks whole files for 12B and under). The
// harness has both tools already; it only needs to stop the model retrying the one it can't use.
export function wholeFileHint(path: string, misses: number): string {
  return `\n[niti: that is ${misses} edits to ${path} in a row that didn't match the file. Stop patching it: read_file ${path} once more, then call write_file with the complete new content of the file.]`;
}

// Without a language server, a JavaScript or TypeScript file is still compiled by Bun's own
// transpiler, in-process, right after it is written: a syntax error, a const assigned to, a name
// declared twice. Two different 9B models failed the same eval task on `const total = …; total =
// total * 0.9`, an error nothing reported until the code ran. Costs nothing and needs no install.
const LOADERS: Record<string, "js" | "jsx" | "ts" | "tsx"> = { js: "js", mjs: "js", cjs: "js", jsx: "jsx", ts: "ts", mts: "ts", cts: "ts", tsx: "tsx" };

export function compileCheck(rel: string, content: string): string {
  const loader = LOADERS[rel.split(".").pop()?.toLowerCase() ?? ""];
  if (!loader) return "";
  try {
    new Bun.Transpiler({ loader }).transformSync(content);
    return twiceDeclared(rel, content) || readInOwnInit(rel, content);
  } catch (err) {
    const list = ((err as { errors?: unknown[] })?.errors ?? [err]) as { message?: string; position?: { line?: number; column?: number; lineText?: string } }[];
    const shown = list.slice(0, 3).map((m) => {
      const at = m.position?.line ? `${rel}:${m.position.line}:${m.position.column ?? 1} ` : `${rel}: `;
      const text = m.position?.lineText?.trim();
      return `${at}${m.message ?? String(m)}${text ? `\n    ${text.slice(0, 160)}` : ""}`;
    });
    return `\n\n[niti: ${rel} won't compile. Fix this before you move on:\n${shown.join("\n")}]`;
  }
}

// `const available = available(id)`: the new binding hides the function of that name, and reading it
// in its own initializer throws "Cannot access 'available' before initialization" whenever the line
// runs. The transpiler accepts it. Gemma 4 12B wrote exactly this in every reservations run, in a
// function its visible test never called. A name read as a property (`.available`) or inside a
// function written in the initializer (not run then) doesn't count.
function readInOwnInit(rel: string, content: string): string {
  const lines = content.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const m = /\b(?:const|let)\s+([A-Za-z_$][\w$]*)\s*=\s*([^;]*)/.exec(lines[i]!);
    if (!m || /=>|\bfunction\b|\bclass\b/.test(m[2]!)) continue;
    const name = m[1]!;
    if (!new RegExp(`(^|[^.\\w$])${name.replace(/\$/g, "\\$")}(?![\\w$])`).test(m[2]!)) continue;
    return `\n\n[niti: ${rel} will throw: ${rel}:${i + 1}:1 "${name}" is read in its own declaration, so it throws "Cannot access '${name}' before initialization" when this line runs. If you meant the function or variable already called ${name}, give the new one another name.\n    ${lines[i]!.trim().slice(0, 160)}]`;
  }
  return "";
}

// Bun's transpiler reads a .js file as a script, where a function declared twice is legal; in an ES
// module (any file with import or export) Node refuses it: "Identifier 'x' has already been
// declared". Qwen3.5-9B lost a task to exactly that, after a second `edit` re-added a helper.
// Top-level declarations only: ones that start a line, as formatted code always writes them.
function twiceDeclared(rel: string, content: string): string {
  if (!/^\s*(import|export)\b/m.test(content)) return "";
  const first = new Map<string, number>();
  const lines = content.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const name = /^(?:export\s+(?:default\s+)?)?(?:async\s+)?function\s*\*?\s*([\w$]+)/.exec(lines[i]!)?.[1];
    if (!name || /;\s*$/.test(lines[i]!)) continue; // a TypeScript overload signature, not a body
    const at = first.get(name);
    if (at !== undefined) return `\n\n[niti: ${rel} won't run: ${rel}:${i + 1}:1 "${name}" has already been declared (first at line ${at}). Keep one of them.\n    ${lines[i]!.trim().slice(0, 160)}]`;
    first.set(name, i + 1);
  }
  return "";
}

// --- Imports that name what isn't exported --------------------------------------------------------
//
// `import { getRecord } from "./service.js"` when service.js has no such export: Node refuses to load
// the whole module ("does not provide an export named"), and so every module that imports it. With no
// language server nothing says so until the code runs, and a test that never loads that file stays
// green. Gemma 4 12B lost the reservations task this way: report.js imported getRecord from the
// service, not the store. Checked both ways after a write: the names the file imports, and the names
// other files import from it (an edit that drops or renames an export).
//
// Plain JavaScript modules only. TypeScript's type-only exports vanish from Bun's scan, so a check
// there would be wrong; TypeScript projects get a language server for this. A target that is
// CommonJS, or re-exports a module the check can't read, is skipped rather than guessed at.
const JS_MODULE = /\.(m?js|jsx)$/;
const MAX_IMPORT_PROBLEMS = 5;

type Imported = { names: string[]; spec: string };

// The relative imports of a module and the names each takes (`default` for a default import).
// Namespace imports take no names, so there is nothing to check.
function importsOf(content: string): Imported[] {
  const out: Imported[] = [];
  const re = /\b(?:import\s+(?:([\w$]+)\s*,?\s*)?(?:\{([^}]*)\})?|export\s*\{([^}]*)\})\s*from\s*["'](\.{1,2}\/[^"']+)["']/g;
  for (const m of content.matchAll(re)) {
    const names = (m[2] ?? m[3] ?? "")
      .split(",")
      .map((n) => n.trim().split(/\s+as\s+/)[0]!.trim())
      .filter((n) => n && !n.startsWith("type ") && n !== "type");
    if (m[1] && m[1] !== "type") names.push("default");
    if (names.length) out.push({ names, spec: m[4]! });
  }
  return out;
}

// The project file an import specifier names, as Node resolves a relative ESM import: the exact path.
function resolveFrom(root: string, from: string, spec: string): string | undefined {
  const rel = posix.normalize(posix.join(posix.dirname(from), spec));
  if (rel.startsWith("..") || !JS_MODULE.test(rel)) return undefined;
  try {
    return statSync(`${root}/${rel}`).isFile() ? rel : undefined;
  } catch {
    return undefined;
  }
}

// What a module exports, following `export * from` through relative files. Undefined when that
// can't be known: CommonJS, a parse error, a re-export from a package or a file that isn't there.
function exportsOf(root: string, rel: string, content: string | undefined, depth = 0): Set<string> | undefined {
  try {
    const text = content ?? readFileSync(`${root}/${rel}`, "utf8");
    if (!/^\s*export\b/m.test(text)) return undefined;
    const names = new Set(new Bun.Transpiler({ loader: rel.endsWith(".jsx") ? "jsx" : "js" }).scan(text).exports);
    for (const m of text.matchAll(/^\s*export\s*\*\s*from\s*["']([^"']+)["']/gm)) {
      const next = m[1]!.startsWith(".") ? resolveFrom(root, rel, m[1]!) : undefined;
      const more = next && depth < 3 ? exportsOf(root, next, undefined, depth + 1) : undefined;
      if (!more) return undefined;
      for (const n of more) if (n !== "default") names.add(n);
    }
    return names;
  } catch {
    return undefined;
  }
}

const listed = (names: Set<string>) => {
  const all = [...names].sort();
  return all.length > 12 ? `${all.slice(0, 12).join(", ")}, …` : all.join(", ") || "nothing";
};

// "" when every name imported to or from the file just written exists.
export function importCheck(root: string, rel: string, content: string): string {
  if (!JS_MODULE.test(rel) || !existsSync(root)) return "";
  const problems: string[] = [];
  // What this file takes from others.
  for (const { names, spec } of importsOf(content)) {
    const target = resolveFrom(root, rel, spec);
    if (!target) {
      // A path that leads nowhere, when a file of that name is elsewhere in the project: a test
      // written at the root importing "./duration.js" for src/duration.js. Gemma 4 12B ran one four
      // times on "Cannot find module" without seeing why. Said only when such a file exists, so a
      // module the agent is about to write isn't flagged.
      const name = posix.basename(spec);
      const elsewhere = JS_MODULE.test(spec) && !existsSync(`${root}/${posix.normalize(posix.join(posix.dirname(rel), spec))}`)
        ? projectFiles(root, [".js", ".mjs", ".jsx"], 200).filter((f) => posix.basename(f) === name && f !== rel)
        : [];
      if (elsewhere.length) {
        const fix = posix.relative(posix.dirname(rel), elsewhere[0]!);
        problems.push(`${rel} imports ${spec}, which doesn't exist — ${elsewhere.join(", ")} does. Paths are relative to ${rel}: "${fix.startsWith(".") ? fix : `./${fix}`}"`);
      }
      continue;
    }
    const has = target && exportsOf(root, target, undefined);
    if (!has) continue;
    const missing = names.filter((n) => !has.has(n));
    if (missing.length) problems.push(`${rel} imports ${missing.join(", ")} from ${spec}, which exports ${listed(has)}`);
  }
  // What others take from this file.
  const mine = exportsOf(root, rel, content);
  if (mine) {
    for (const other of projectFiles(root, [".js", ".mjs", ".jsx"], 200)) {
      if (other === rel || problems.length >= MAX_IMPORT_PROBLEMS) continue;
      let text: string;
      try {
        text = readFileSync(`${root}/${other}`, "utf8");
      } catch {
        continue;
      }
      for (const { names, spec } of importsOf(text)) {
        if (resolveFrom(root, other, spec) !== rel) continue;
        const missing = names.filter((n) => !mine.has(n));
        if (missing.length) problems.push(`${other} imports ${missing.join(", ")} from ${rel}, which now exports ${listed(mine)}`);
      }
    }
  }
  if (!problems.length) return "";
  return `\n\n[niti: Node won't load a module whose imports don't resolve:\n${problems.slice(0, MAX_IMPORT_PROBLEMS).map((p) => `- ${p}`).join("\n")}]`;
}
