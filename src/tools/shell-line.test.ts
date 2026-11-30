import { test, expect } from "bun:test";
import { parseShellLine, looksLikeShellLine, writesOf, readsOf, type ShellLine } from "./shell-line.ts";

const ok = (text: string): ShellLine => {
  const r = parseShellLine(text);
  if (!r.ok) throw new Error(`refused ${JSON.stringify(text)}: ${r.reason}`);
  return r.line;
};
const refused = (text: string): string => {
  const r = parseShellLine(text);
  if (r.ok) throw new Error(`accepted ${JSON.stringify(text)}`);
  return r.reason;
};

test("the lines models actually write parse into their commands", () => {
  expect(ok("npm test 2>&1 | tail -40")).toEqual({
    commands: [
      { argv: ["npm", "test"], env: [], redirects: [{ fd: 2, op: ">&", target: "1" }] },
      { argv: ["tail", "-40"], env: [], redirects: [] },
    ],
    ops: ["|"],
  });
  expect(ok("cd web && npm run build").commands.map((c) => c.argv)).toEqual([["cd", "web"], ["npm", "run", "build"]]);
  expect(ok("git status; git diff --stat").ops).toEqual([";"]);
  expect(ok("test -f a.txt || echo missing").ops).toEqual(["||"]);
  expect(ok("node gen.js > out.json").commands[0]!.redirects).toEqual([{ fd: 1, op: ">", target: "out.json" }]);
  expect(ok("sort < names.txt >> sorted.txt").commands[0]!.redirects).toEqual([
    { fd: 0, op: "<", target: "names.txt" },
    { fd: 1, op: ">>", target: "sorted.txt" },
  ]);
  expect(ok("npm test\nnpm run lint\n").commands.length).toBe(2);
  expect(ok("NODE_ENV=test CI=1 npm test | head").commands[0]).toEqual({ argv: ["npm", "test"], env: ["NODE_ENV=test", "CI=1"], redirects: [] });
});

test("quotes and escapes keep operators and spaces as text", () => {
  expect(ok(`grep -rn "a && b" src | wc -l`).commands[0]!.argv).toEqual(["grep", "-rn", "a && b", "src"]);
  expect(ok(`echo 'it''s; fine' > x.txt`).commands[0]!.argv).toEqual(["echo", "its; fine"]);
  expect(ok(`echo "say \\"hi\\"" | cat`).commands[0]!.argv).toEqual(["echo", 'say "hi"']);
  expect(ok(`find . -name '*.js' -exec grep -l x {} \\; | head`).commands[0]!.argv).toEqual(["find", ".", "-name", "*.js", "-exec", "grep", "-l", "x", "{}", ";"]);
  expect(ok("ls src/*.ts | wc -l").commands[0]!.argv).toEqual(["ls", "src/*.ts"]); // a glob is still a word
});

test("anything filled in or run by the shell at run time is refused, with how to write it instead", () => {
  expect(refused("echo $HOME | cat")).toContain("$");
  expect(refused("cat $(ls) | wc")).toContain("$");
  expect(refused('echo "$PATH" && ls')).toContain("$");
  expect(refused("echo `whoami` && ls")).toContain("backticks");
  expect(refused("(cd web && npm test)")).toContain("subshell");
  expect(refused("cat src/{a,b}.js | wc")).toContain("brace");
  expect(refused("cat ~/.ssh/id_rsa | wc")).toContain("home");
  expect(refused("npm run dev &")).toContain("background");
  expect(refused("npm test & npm run lint")).toContain("background");
  expect(refused("cat <<EOF > x\nhi\nEOF")).toContain("heredoc");
  expect(refused("npm test |& tee log")).toContain("2>&1 |");
  expect(refused("npm test &> log")).toContain("> file 2>&1");
  expect(refused("npm test >&log.txt; ls")).toContain("bash-only");
  expect(refused("ls # list")).toContain("comment");
});

test("lines that would be scripts, change the shell, or load code are refused", () => {
  expect(refused("for f in a b; do echo $f; done")).toBeTruthy();
  expect(refused("if true; then ls; fi")).toContain("if");
  expect(refused("eval ls && pwd")).toContain("eval");
  expect(refused("source env.sh && npm test")).toContain("source");
  expect(refused(". env.sh && npm test")).toContain(".");
  expect(refused("export X=1 && npm test")).toContain("export");
  expect(refused("PATH=./evil:/usr/bin ls && pwd")).toContain("PATH");
  expect(refused("NODE_OPTIONS=--require=./x.js npm test | cat")).toContain("NODE_OPTIONS");
  expect(refused("DYLD_INSERT_LIBRARIES=x.dylib ls; pwd")).toContain("DYLD_INSERT_LIBRARIES");
});

test("broken lines are refused rather than guessed at", () => {
  expect(refused("npm test &&")).toContain("empty command");
  expect(refused("| grep x")).toContain("empty command");
  expect(refused("ls ;; pwd")).toContain(";;");
  expect(refused("echo 'unclosed | cat")).toContain("unclosed");
  expect(refused('echo "unclosed | cat')).toContain("unclosed");
  expect(refused("ls >")).toContain("no target");
  expect(refused("cat > out*.txt; ls")).toContain("wildcard");
  expect(refused("> out.txt")).toContain("no program");
});

test("only text with shell syntax outside quotes counts as a line", () => {
  expect(looksLikeShellLine("npm test")).toBe(false);
  expect(looksLikeShellLine('grep "a|b" src')).toBe(false);
  expect(looksLikeShellLine("find . -exec ls {} \\;")).toBe(false);
  expect(looksLikeShellLine("npm test | tail")).toBe(true);
  expect(looksLikeShellLine("npm test 2>&1")).toBe(true);
  expect(looksLikeShellLine("a\nb")).toBe(true);
});

test("the files a line writes and reads, /dev/null and stream joins aside", () => {
  const line = ok("sort < in.txt > out.txt 2>/dev/null; cat log >> all.log 2>&1");
  expect(writesOf(line)).toEqual(["out.txt", "all.log"]);
  expect(readsOf(line)).toEqual(["in.txt"]);
});
