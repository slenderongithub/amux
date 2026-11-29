// Shell command lines for cloud models: `npm test 2>&1 | tail -40`, `cd web && npm run build`,
// `node gen.js > out.json`. Frontier models are trained on a shell (Claude Code's Bash tool runs one;
// Codex passes the model's line to `bash -lc`), and niti's literal-argv shell made every pipe or
// `&&` they wrote reach the program as an argument.
//
// What runs is `/bin/sh -c <line>`, but only a line this parser fully understands: plain words and
// quotes, `&&`, `||`, `;`, `|`, newlines, and redirects to and from files. Every command in it is
// then judged by the same checks a single command gets (agent.ts), and every redirect target by the
// path checks. Anything whose meaning depends on the shell at run time (a variable, `$(…)`,
// backticks, a subshell, brace expansion, `~`, a background job, a heredoc, `eval`) is refused
// with how to write it instead. This is Claude Code's fail-closed rule (anything its bash AST walk
// doesn't recognise is "too complex" and asks) and Codex's (its parser allows only word tokens and
// `&&`, `||`, `;`, `|`); refusing rather than asking keeps a model working with no one at the keys.
//
// POSIX only, because /bin/sh is what runs it: `|&` and `&>` (bash) are refused with their POSIX form.

export interface Redirect {
  fd: number; // the stream redirected: 0 in, 1 out, 2 err
  op: ">" | ">>" | "<" | ">&" | "<&";
  target: string; // a path, or for >& / <& the stream number it is joined to
}

export interface Command {
  argv: string[];
  env: string[]; // leading NAME=value assignments, from SAFE_ENV only
  redirects: Redirect[];
}

export interface ShellLine {
  commands: Command[];
  ops: string[]; // between commands: "&&", "||", ";", "|"
}

export type Parsed = { ok: true; line: ShellLine } | { ok: false; reason: string };

// Assignments that only change how a program reports or behaves, never what code it loads. A
// PATH, NODE_OPTIONS, LD_PRELOAD or DYLD_* assignment runs code the command line doesn't show.
const SAFE_ENV = new Set(["NODE_ENV", "CI", "DEBUG", "FORCE_COLOR", "NO_COLOR", "TZ", "LANG", "LC_ALL", "PORT", "RUST_BACKTRACE", "PYTHONUNBUFFERED", "TERM", "COLUMNS", "GOFLAGS"]);

// Words that would make the line a program in its own right, or change the shell for the commands
// after them, so judging each command alone would be judging the wrong thing.
const STRUCTURAL = new Set([
  "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "in", "function", "select",
  "eval", "source", ".", "exec", "trap", "alias", "unalias", "set", "export", "unset", "readonly", "declare", "typeset", "local", "shopt", "!", "[[", "]]", "{", "}",
]);

type Token = { t: "word"; v: string; quoted: boolean } | { t: "op"; v: string } | { t: "redir"; fd: number; op: Redirect["op"] };

class Refuse extends Error {}

const why = {
  dollar: "it uses $ (a variable or $(…)), which the shell fills in at run time. Run that part as its own call and use what it printed",
  backtick: "it uses backticks (command substitution). Run the inner command as its own call and use what it printed",
  paren: "it uses ( or ) (a subshell or a group). Use cd dir && cmd, or separate calls",
  brace: "it uses brace expansion like {a,b}. Write each path out",
  tilde: "it starts a word with ~, the home folder. Use a path inside the project",
  background: "it ends a command with & (a background job). niti waits for every command; run it in the foreground",
  pipeAmp: "|& is bash-only. Write 2>&1 | instead",
  ampRedirect: "&> is bash-only. Write > file 2>&1 instead",
  heredoc: "it uses a heredoc (<<). Write the text to a file with write_file, then pass the file",
  comment: "it contains a # comment. Leave the comment out",
};

function tokenize(text: string): Token[] {
  const out: Token[] = [];
  let word = "";
  let inWord = false;
  let quoted = false;
  const end = () => {
    if (inWord) out.push({ t: "word", v: word, quoted });
    word = "";
    inWord = false;
    quoted = false;
  };
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    const next = text[i + 1];
    if (c === " " || c === "\t") {
      end();
    } else if (c === "\n") {
      end();
      out.push({ t: "op", v: ";" });
    } else if (c === "'") {
      const close = text.indexOf("'", i + 1);
      if (close < 0) throw new Refuse("it has an unclosed ' quote");
      word += text.slice(i + 1, close);
      inWord = quoted = true;
      i = close;
    } else if (c === '"') {
      inWord = quoted = true;
      for (i++; ; i++) {
        if (i >= text.length) throw new Refuse('it has an unclosed " quote');
        const d = text[i]!;
        if (d === '"') break;
        if (d === "$") throw new Refuse(why.dollar);
        if (d === "`") throw new Refuse(why.backtick);
        if (d === "\\" && i + 1 < text.length && '"\\$`\n'.includes(text[i + 1]!)) {
          i++;
          if (text[i] !== "\n") word += text[i];
          continue;
        }
        word += d;
      }
    } else if (c === "\\") {
      if (next === undefined) throw new Refuse("it ends in a lone backslash");
      i++;
      if (next !== "\n") {
        word += next;
        inWord = quoted = true;
      }
    } else if (c === "$") {
      throw new Refuse(why.dollar);
    } else if (c === "`") {
      throw new Refuse(why.backtick);
    } else if (c === "(" || c === ")") {
      throw new Refuse(why.paren);
    } else if (c === "~" && !inWord) {
      throw new Refuse(why.tilde);
    } else if (c === "#" && !inWord) {
      throw new Refuse(why.comment);
    } else if (c === "&") {
      if (next === "&") {
        end();
        out.push({ t: "op", v: "&&" });
        i++;
      } else if (next === ">") {
        throw new Refuse(why.ampRedirect);
      } else {
        throw new Refuse(why.background);
      }
    } else if (c === "|") {
      end();
      if (next === "|") {
        out.push({ t: "op", v: "||" });
        i++;
      } else if (next === "&") {
        throw new Refuse(why.pipeAmp);
      } else {
        out.push({ t: "op", v: "|" });
      }
    } else if (c === ";") {
      if (next === ";") throw new Refuse("it uses ;; (case syntax)");
      end();
      out.push({ t: "op", v: ";" });
    } else if (c === ">" || c === "<") {
      // A redirect's stream number is the digits written right before it: `2>`, `1>&2`.
      let fd = c === ">" ? 1 : 0;
      if (inWord && !quoted && /^\d+$/.test(word)) {
        fd = Number(word);
        word = "";
        inWord = false;
      } else {
        end();
      }
      let op: Redirect["op"];
      if (c === "<" && next === "<") throw new Refuse(why.heredoc);
      if (c === "<" && next === ">") throw new Refuse("it opens a file for reading and writing (<>)");
      if (c === ">" && next === ">") {
        op = ">>";
        i++;
      } else if (next === "&") {
        op = c === ">" ? ">&" : "<&";
        i++;
      } else if (c === ">" && next === "|") {
        op = ">"; // >| is > that ignores noclobber
        i++;
      } else {
        op = c;
      }
      out.push({ t: "redir", fd, op });
    } else {
      if (c === "{" || c === "}") {
        // `{}` (find -exec's placeholder) is a plain word; {a,b} and {1..3} expand.
        const close = text.indexOf("}", i);
        const inner = c === "{" && close > i ? text.slice(i + 1, close) : "";
        if (c === "{" && (inner.includes(",") || inner.includes(".."))) throw new Refuse(why.brace);
      }
      word += c;
      inWord = true;
    }
  }
  end();
  return out;
}

export function parseShellLine(text: string): Parsed {
  let tokens: Token[];
  try {
    tokens = tokenize(text.trim());
  } catch (err) {
    if (err instanceof Refuse) return { ok: false, reason: err.message };
    throw err;
  }
  // A trailing newline or ; ends the last command; it isn't an empty one after it.
  while (tokens.length && tokens.at(-1)!.t === "op" && (tokens.at(-1) as { v: string }).v === ";") tokens.pop();
  const commands: Command[] = [];
  const ops: string[] = [];
  let cur: Command = { argv: [], env: [], redirects: [] };
  const finish = () => {
    if (!cur.argv.length) throw new Refuse(cur.redirects.length || cur.env.length ? "a command in it has no program" : "it has an empty command (an operator with nothing on one side)");
    commands.push(cur);
    cur = { argv: [], env: [], redirects: [] };
  };
  try {
    for (let k = 0; k < tokens.length; k++) {
      const tok = tokens[k]!;
      if (tok.t === "op") {
        finish();
        ops.push(tok.v);
      } else if (tok.t === "redir") {
        const target = tokens[k + 1];
        if (target?.t !== "word") throw new Refuse("a redirect in it has no target");
        k++;
        if ((tok.op === ">&" || tok.op === "<&") && !/^(\d+|-)$/.test(target.v)) throw new Refuse(`${tok.op}${target.v} is bash-only. Write > file 2>&1 instead`);
        if (tok.op !== ">&" && tok.op !== "<&" && /[*?[]/.test(target.v) && !target.quoted) throw new Refuse("a redirect target in it has a wildcard. Name the file");
        cur.redirects.push({ fd: tok.fd, op: tok.op, target: target.v });
      } else if (!cur.argv.length && !tok.quoted && /^[A-Za-z_][A-Za-z0-9_]*=/.test(tok.v)) {
        const name = tok.v.slice(0, tok.v.indexOf("="));
        if (!SAFE_ENV.has(name)) throw new Refuse(`it sets ${name}, which can change what code runs. Pass settings as arguments, or ask the user to set ${name}`);
        cur.env.push(tok.v);
      } else {
        if (!cur.argv.length && !tok.quoted && STRUCTURAL.has(tok.v)) throw new Refuse(`it uses the shell's ${tok.v}, which makes the line a script. Make one call per command`);
        cur.argv.push(tok.v);
      }
    }
    finish();
  } catch (err) {
    if (err instanceof Refuse) return { ok: false, reason: err.message };
    throw err;
  }
  return { ok: true, line: { commands, ops } };
}

// Whether `text` has shell syntax outside quotes: an operator, a redirect or a newline. Without
// any, a command string is split into a program and its arguments as it always was.
export function looksLikeShellLine(text: string): boolean {
  let quote: string | null = null;
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    if (quote) {
      if (c === quote) quote = null;
      else if (c === "\\" && quote === '"') i++;
      continue;
    }
    if (c === "\\") {
      i++;
      continue;
    }
    if (c === "'" || c === '"') quote = c;
    else if ("|&;<>\n".includes(c)) return true;
  }
  return false;
}

// The files a line writes through redirects (/dev/null aside), and the ones it reads from.
export function writesOf(line: ShellLine): string[] {
  return line.commands.flatMap((c) => c.redirects.filter((r) => (r.op === ">" || r.op === ">>") && r.target !== "/dev/null").map((r) => r.target));
}
export function readsOf(line: ShellLine): string[] {
  return line.commands.flatMap((c) => c.redirects.filter((r) => r.op === "<").map((r) => r.target));
}

// One command as the rest of niti phrases it: the program, then its arguments.
export function commandText(c: Command): string {
  return c.argv.join(" ");
}
