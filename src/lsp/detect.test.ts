import { test, expect } from "bun:test";
import { mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { detectLspServers } from "./detect.ts";
import { lspDetection } from "../config/config.ts";

const which = (have: string[]) => (c: string) => (have.includes(c) ? `/usr/bin/${c}` : null);
const project = (files: string[]) => {
  const root = mkdtempSync(join(tmpdir(), "niti-lsp-"));
  for (const f of files) {
    mkdirSync(join(root, f, ".."), { recursive: true });
    writeFileSync(join(root, f), "");
  }
  return root;
};

test("the project's languages get their installed servers; missing ones and other languages don't", () => {
  const root = project(["package.json", "go.mod"]);
  const found = detectLspServers(root, [], which(["typescript-language-server", "rust-analyzer"]));
  expect(found).toEqual([{ name: "typescript", command: "/usr/bin/typescript-language-server", args: ["--stdio"], extensions: [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"] }]);
});

test("a project's own node_modules server comes first; basedpyright before pyright", () => {
  const root = project(["tsconfig.json", "node_modules/.bin/typescript-language-server", "pyproject.toml"]);
  const found = detectLspServers(root, [], which(["typescript-language-server", "pyright-langserver", "basedpyright-langserver"]));
  expect(found.map((s) => s.command)).toEqual([join(root, "node_modules/.bin/typescript-language-server"), "/usr/bin/basedpyright-langserver"]);
});

test("a server agents.yaml names keeps its extensions", () => {
  const root = project(["Cargo.toml", "package.json"]);
  const configured = [{ name: "ts", command: "deno", args: ["lsp"], extensions: [".ts"] }];
  expect(detectLspServers(root, configured, which(["typescript-language-server", "rust-analyzer"])).map((s) => s.name)).toEqual(["rust"]);
});

test("lsp: false turns detection off", () => {
  const dir = mkdtempSync(join(tmpdir(), "niti-lsp-cfg-"));
  const yaml = join(dir, "agents.yaml");
  writeFileSync(yaml, "lsp: false\n");
  expect(lspDetection(yaml)).toBe(false);
  writeFileSync(yaml, "agents: []\n");
  expect(lspDetection(yaml)).toBe(true);
});
