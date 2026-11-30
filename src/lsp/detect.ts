// Language servers niti starts without an `lsp:` block: the ones for the languages this project is
// written in, when the server is installed. Until now a server ran only if agents.yaml named it, so
// the errors a write gets back (agent/feedback.ts) reached almost nobody. OpenCode starts its
// servers the same way, from the project's files and what is on PATH.
//
// Servers start lazily, on a file of their language, so naming one here costs nothing until an
// agent writes or asks about such a file. `lsp: false` in agents.yaml turns detection off; a server
// named under `lsp:` wins for its extensions.
import { existsSync } from "node:fs";
import { join } from "node:path";
import type { LspServerConfig } from "./registry.ts";

interface Known {
  name: string;
  markers: string[];
  commands: { command: string; args?: string[] }[]; // tried in order
  extensions: string[];
}

const KNOWN: Known[] = [
  {
    name: "typescript",
    markers: ["tsconfig.json", "jsconfig.json", "package.json"],
    commands: [{ command: "node_modules/.bin/typescript-language-server", args: ["--stdio"] }, { command: "typescript-language-server", args: ["--stdio"] }],
    extensions: [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"],
  },
  { name: "go", markers: ["go.mod"], commands: [{ command: "gopls" }], extensions: [".go"] },
  {
    name: "python",
    markers: ["pyproject.toml", "requirements.txt", "setup.py", "setup.cfg"],
    commands: [{ command: "basedpyright-langserver", args: ["--stdio"] }, { command: "pyright-langserver", args: ["--stdio"] }],
    extensions: [".py"],
  },
  { name: "rust", markers: ["Cargo.toml"], commands: [{ command: "rust-analyzer" }], extensions: [".rs"] },
];

export type Which = (command: string) => string | null;

export function detectLspServers(root: string, configured: LspServerConfig[], which: Which = (c) => Bun.which(c)): LspServerConfig[] {
  const taken = new Set(configured.flatMap((s) => s.extensions.map((e) => e.toLowerCase())));
  const found: LspServerConfig[] = [];
  for (const k of KNOWN) {
    if (!k.markers.some((m) => existsSync(join(root, m)))) continue;
    if (k.extensions.some((e) => taken.has(e))) continue;
    for (const c of k.commands) {
      const path = c.command.includes("/") ? (existsSync(join(root, c.command)) ? join(root, c.command) : null) : which(c.command);
      if (!path) continue;
      found.push({ name: k.name, command: path, ...(c.args ? { args: c.args } : {}), extensions: k.extensions });
      break;
    }
  }
  return found;
}
