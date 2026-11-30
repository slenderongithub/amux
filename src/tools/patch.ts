// OpenAI's `apply_patch` edit format, for GPT models. Codex's own guidance: "We strongly recommend
// using our exact apply_patch implementation as the model has been trained to excel at this diff
// format" (OpenAI Codex prompting guide), and edit format alone moves GPT scores by tens of points
// on aider's benchmark. So the grammar and the matching rules below follow codex-rs/apply-patch:
// hunks located by their context lines, searched for exactly, then ignoring trailing whitespace,
// then ignoring surrounding whitespace, then with typographic punctuation folded to ASCII.
//
// This module only parses a patch and computes the files it produces. Writing them is the agent's
// job (agent.ts applyPatch): each file goes through the same approval, lock, checkpoint, secret and
// teammate gates as an `edit` or `write_file` would, because that is what it becomes.

export type PatchOp =
  | { kind: "add"; path: string; content: string }
  | { kind: "delete"; path: string }
  | { kind: "update"; path: string; moveTo?: string; chunks: Chunk[] };

export interface Chunk {
  anchor?: string; // the text after "@@", a line to find before the change (a function, a class)
  oldLines: string[];
  newLines: string[];
  // For each new line that is a context line, its index in oldLines. Applying keeps the file's own
  // text for those (a context line matched loosely, by its trimmed or folded text, isn't rewritten
  // to the model's copy of it: Codex writes the patch's copy back, quietly changing curly quotes and
  // trailing spaces the change never meant to touch).
  context: (number | undefined)[];
  eof: boolean; // "*** End of File": the change is at the end of the file
}

const BEGIN = "*** Begin Patch";
const END = "*** End Patch";
const ADD = "*** Add File: ";
const DELETE = "*** Delete File: ";
const UPDATE = "*** Update File: ";
const MOVE = "*** Move to: ";
const EOF_MARK = "*** End of File";

export class PatchError extends Error {}

// Models wrap the patch the way they would on a command line: `apply_patch <<'EOF' … EOF`, in a
// code fence, or with stray blank lines around it. Codex accepts the heredoc form; so does this.
export function unwrapPatch(text: string): string {
  let t = text.replace(/\r\n/g, "\n").trim();
  t = t.replace(/^```[\w-]*\n([\s\S]*?)\n```$/, "$1").trim();
  t = t.replace(/^apply_patch\s*/, "");
  const heredoc = /^<<\s*['"]?(\w+)['"]?\n([\s\S]*)\n\1$/.exec(t);
  if (heredoc) t = heredoc[2]!;
  return t.trim();
}

export function parsePatch(text: string): PatchOp[] {
  const lines = unwrapPatch(text).split("\n");
  if (lines[0]?.trim() !== BEGIN) throw new PatchError(`the patch must start with "${BEGIN}"`);
  // A missing end marker is forgiven when the patch is otherwise whole: the model stopped one line
  // early, and nothing it wrote is ambiguous for it.
  const last = lines.findLastIndex((l) => l.trim() === END);
  const body = lines.slice(1, last > 0 ? last : lines.length);
  const ops: PatchOp[] = [];
  let i = 0;
  while (i < body.length) {
    const line = body[i]!;
    if (line.trim() === "") {
      i++;
      continue;
    }
    if (line.startsWith(ADD)) {
      const path = fileName(line.slice(ADD.length));
      const content: string[] = [];
      i++;
      while (i < body.length && !body[i]!.startsWith("*** ")) {
        const l = body[i]!;
        if (!l.startsWith("+")) throw new PatchError(`in "${ADD}${path}", every line must start with "+" (line: ${JSON.stringify(l.slice(0, 60))})`);
        content.push(l.slice(1));
        i++;
      }
      ops.push({ kind: "add", path, content: content.length ? `${content.join("\n")}\n` : "" });
    } else if (line.startsWith(DELETE)) {
      ops.push({ kind: "delete", path: fileName(line.slice(DELETE.length)) });
      i++;
    } else if (line.startsWith(UPDATE)) {
      const path = fileName(line.slice(UPDATE.length));
      i++;
      let moveTo: string | undefined;
      if (body[i]?.startsWith(MOVE)) {
        moveTo = fileName(body[i]!.slice(MOVE.length));
        i++;
      }
      const chunks: Chunk[] = [];
      let cur: Chunk | undefined;
      while (i < body.length && !isFileHeader(body[i]!)) {
        const l = body[i]!;
        if (l.startsWith("@@")) {
          cur = { anchor: l.slice(2).trim() || undefined, oldLines: [], newLines: [], context: [], eof: false };
          chunks.push(cur);
        } else if (l.trim() === EOF_MARK) {
          if (cur) cur.eof = true;
        } else {
          // The first hunk of a file may leave out its "@@" line.
          if (!cur) chunks.push((cur = { oldLines: [], newLines: [], context: [], eof: false }));
          const sign = l[0];
          const rest = l.slice(1);
          const both = (text: string) => {
            cur!.context[cur!.newLines.length] = cur!.oldLines.length;
            cur!.oldLines.push(text);
            cur!.newLines.push(text);
          };
          if (sign === "+") cur.newLines.push(rest);
          else if (sign === "-") cur.oldLines.push(rest);
          else if (sign === " ") both(rest);
          else if (l === "") both(""); // a blank context line whose leading space an editor trimmed
          else {
            throw new PatchError(`in "${UPDATE}${path}", a line must start with " ", "+" or "-" (or "@@" for a new hunk): ${JSON.stringify(l.slice(0, 60))}`);
          }
        }
        i++;
      }
      if (!chunks.some((c) => c.oldLines.length || c.newLines.length) && !moveTo) throw new PatchError(`"${UPDATE}${path}" has no changes`);
      ops.push({ kind: "update", path, moveTo, chunks });
    } else {
      throw new PatchError(`expected "${ADD}", "${DELETE}" or "${UPDATE}", got ${JSON.stringify(line.slice(0, 60))}`);
    }
  }
  if (ops.length === 0) throw new PatchError("the patch changes no files");
  return ops;
}

const isFileHeader = (l: string) => l.startsWith(ADD) || l.startsWith(DELETE) || l.startsWith(UPDATE);

function fileName(raw: string): string {
  const p = raw.trim();
  if (!p) throw new PatchError("a file header names no file");
  return p;
}

// The paths a patch writes, for what reads it makes stale (context.ts). Never throws.
export function patchPaths(text: string): string[] {
  try {
    return parsePatch(text).flatMap((op) => (op.kind === "update" && op.moveTo ? [op.path, op.moveTo] : [op.path]));
  } catch {
    return [];
  }
}

// --- Applying an update --------------------------------------------------------------------------

// Typographic punctuation a model may write for the ASCII in the file, or the other way round.
const PUNCT: Record<string, string> = {
  "‐": "-", "‑": "-", "‒": "-", "–": "-", "—": "-", "―": "-", "−": "-",
  "‘": "'", "’": "'", "‚": "'", "‛": "'",
  "“": '"', "”": '"', "„": '"', "‟": '"',
  " ": " ", " ": " ", " ": " ", " ": " ", " ": " ",
};
const fold = (s: string) => s.trim().replace(/[‐-―−‘-‟     ]/g, (c) => PUNCT[c] ?? c);

// Where `pattern` occurs in `lines` at or after `start`, under ever looser comparisons. With `eof`,
// the end of the file is tried first.
export function seek(lines: string[], pattern: string[], start: number, eof: boolean): number | undefined {
  if (pattern.length === 0) return start;
  if (pattern.length > lines.length) return undefined;
  const compares: ((a: string, b: string) => boolean)[] = [
    (a, b) => a === b,
    (a, b) => a.trimEnd() === b.trimEnd(),
    (a, b) => a.trim() === b.trim(),
    (a, b) => fold(a) === fold(b),
  ];
  const from = eof ? lines.length - pattern.length : start;
  for (const eq of compares) {
    for (let i = Math.max(0, from); i <= lines.length - pattern.length; i++) {
      if (pattern.every((p, k) => eq(lines[i + k]!, p))) return i;
    }
  }
  // At the end of the file and not found there: anywhere after start, as a normal hunk.
  return eof && from !== start ? seek(lines, pattern, start, false) : undefined;
}

export function applyChunks(before: string, chunks: Chunk[], path: string): string {
  const lines = before.split("\n");
  // A file ending in a newline splits to a final "", which no hunk's lines describe.
  if (lines.at(-1) === "") lines.pop();
  const replacements: { at: number; remove: number; insert: string[] }[] = [];
  let index = 0;
  for (const chunk of chunks) {
    if (chunk.anchor) {
      const at = seek(lines, [chunk.anchor], index, false);
      if (at === undefined) throw new PatchError(`${path}: couldn't find the line "${chunk.anchor}" named after @@`);
      index = at + 1;
    }
    if (chunk.oldLines.length === 0) {
      // Pure addition: after the @@ line when there is one, else at the end of the file.
      replacements.push({ at: chunk.anchor ? index : lines.length, remove: 0, insert: chunk.newLines });
      continue;
    }
    let old = chunk.oldLines;
    let neu = chunk.newLines;
    let at = seek(lines, old, index, chunk.eof);
    // A trailing blank context line stands for the file's final newline, which isn't a line here.
    if (at === undefined && old.at(-1) === "") {
      old = old.slice(0, -1);
      if (neu.at(-1) === "") neu = neu.slice(0, -1);
      at = seek(lines, old, index, chunk.eof);
    }
    if (at === undefined) {
      throw new PatchError(`${path}: these lines aren't in the file${index > 0 ? " after the previous hunk" : ""}:\n${chunk.oldLines.slice(0, 6).join("\n")}${chunk.oldLines.length > 6 ? "\n…" : ""}\nRead the file again and copy the context lines exactly.`);
    }
    const found = at;
    const insert = neu.map((l, j) => {
      const k = chunk.context[j];
      return k !== undefined && k < old.length ? lines[found + k]! : l;
    });
    replacements.push({ at, remove: old.length, insert });
    index = at + old.length;
  }
  // From the bottom up, so each replacement's index still points where it was found.
  for (const r of [...replacements].sort((a, b) => b.at - a.at)) lines.splice(r.at, r.remove, ...r.insert);
  return lines.length ? `${lines.join("\n")}\n` : "";
}

export const PATCH_DESCRIPTION = `Use the \`apply_patch\` tool to edit files. Pass the whole patch as \`input\`.
Your patch language is a stripped-down, file-oriented diff format designed to be easy to parse and safe to apply:

*** Begin Patch
[ one or more file sections ]
*** End Patch

Each file section starts with one of three headers:
*** Add File: <path> - create a new file. Every following line is a + line (the initial contents).
*** Delete File: <path> - remove an existing file. Nothing follows.
*** Update File: <path> - patch an existing file in place (optionally followed by *** Move to: <new path> to rename it).
Then one or more hunks, each introduced by @@ (optionally followed by a line such as a function or class header that comes before the change). Within a hunk each line starts with " " (context), "-" (remove) or "+" (add).
Show 3 lines of context above and below each change. If 3 lines don't identify the place uniquely, put the enclosing class or function after @@ (several @@ lines may be used to narrow it down).

Example:
*** Begin Patch
*** Add File: hello.txt
+Hello world
*** Update File: src/app.py
*** Move to: src/main.py
@@ def greet():
-print("Hi")
+print("Hello, world!")
*** Delete File: obsolete.txt
*** End Patch

Remember: always include a header with the action (Add/Delete/Update); prefix new lines with + even when creating a file; paths are relative to the project, never absolute.`;

// The smallest edit that turns `before` into `after`: the changed lines, widened by context lines
// until the old text occurs once in the file. The agent runs a patched file as this one `edit`, so
// the approval dialog shows the lines that change rather than the whole file out and back in.
export function minimalEdit(before: string, after: string): { oldString: string; newString: string } {
  const a = before.split("\n");
  const b = after.split("\n");
  let p = 0;
  while (p < a.length && p < b.length && a[p] === b[p]) p++;
  let s = 0;
  while (s < a.length - p && s < b.length - p && a[a.length - 1 - s] === b[b.length - 1 - s]) s++;
  const endA = a.length - s;
  const endB = b.length - s;
  // Removing or inserting whole lines takes a neighbour along, which carries the line break the
  // lines had: "a" → "" out of "a\nb" leaves "\nb", where "a\nb" → "b" leaves "b".
  for (let c = p === endA || p === endB ? 1 : 0; ; c++) {
    const lo = Math.max(0, p - c);
    const hi = Math.min(a.length, endA + c);
    const oldString = a.slice(lo, hi).join("\n");
    const whole = lo === 0 && hi === a.length;
    if (whole || (oldString.trim() !== "" && once(before, oldString))) {
      return { oldString, newString: [...a.slice(lo, p), ...b.slice(p, endB), ...a.slice(endA, hi)].join("\n") };
    }
  }
}

function once(text: string, part: string): boolean {
  const at = text.indexOf(part);
  return at >= 0 && text.indexOf(part, at + 1) < 0;
}
