// What a write tells the model beyond "wrote x": the errors the language server finds in the file
// right after the change. OpenCode appends them to every edit's result, and Claude Code shows them
// under the edit once a language server is installed. A type error or a missing import the edit
// introduced is seen on the same turn, not several turns later when the build runs (or never, for
// an agent that stops first). It costs no prompt tokens when the edit is clean.
//
// Only errors: warnings and hints on every edit are noise a model will try to "fix". Only what is
// new: a file that already had three errors before the agent touched it would otherwise repeat
// them under every edit, and the model would start fixing code the task never asked it to touch.
import type { LspRegistry } from "../lsp/registry.ts";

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
    return twiceDeclared(rel, content);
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
