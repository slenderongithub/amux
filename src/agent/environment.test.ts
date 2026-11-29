import { test, expect } from "bun:test";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { environmentSection, type Probe } from "./environment.ts";

const now = new Date("2026-11-29T10:00:00Z");
// A machine with node and git, without bun or python.
const probe: Probe = (cmd, args) => {
  if (cmd === "node") return "v22.3.0";
  if (cmd === "git" && args.includes("rev-parse")) return "main";
  if (cmd === "git" && args.includes("status")) return " M src/a.ts\n?? b.ts";
  return undefined;
};

test("an npm project: date, platform, git, its runtimes, package manager, scripts and checks", () => {
  const root = mkdtempSync(join(tmpdir(), "niti-env-"));
  writeFileSync(join(root, "package.json"), JSON.stringify({ scripts: { test: "x", typecheck: "tsc", "test:e2e": "y", postinstall: "z" } }));
  writeFileSync(join(root, "package-lock.json"), "{}");
  const s = environmentSection(root, { probe, now, platform: "darwin", arch: "arm64" });
  expect(s).toContain("- Date: 2026-11-29. Platform: macOS (arm64).");
  expect(s).toContain("- Git: on branch main, 2 uncommitted changes.");
  expect(s).toContain("- Installed: node 22.3.0. Not installed: bun.");
  expect(s).toContain("- Package manager: npm (from the lockfile).");
  expect(s).toContain("- package.json scripts: test, typecheck, test:e2e.");
  expect(s).toContain("- niti checks your changes with: npm run typecheck.");
  expect(s).not.toContain("postinstall");
});

test("an empty folder lists the general runtimes, and says when it isn't a git repository", () => {
  const root = mkdtempSync(join(tmpdir(), "niti-env-"));
  const s = environmentSection(root, { probe: (c) => (c === "python3" ? "Python 3.12.4" : undefined), now });
  expect(s).toContain("- Git: not a git repository.");
  expect(s).toContain("- Installed: python3 3.12.4. Not installed: node, bun.");
  expect(s).not.toContain("Package manager");
});

test("a clean tree says so; git: false leaves git out; the engine's checks replace detection", () => {
  const root = mkdtempSync(join(tmpdir(), "niti-env-"));
  writeFileSync(join(root, "go.mod"), "module x\n");
  const clean: Probe = (cmd, args) => (cmd === "git" ? (args.includes("status") ? "" : "main") : cmd === "go" ? "go version go1.23.2 darwin/arm64" : undefined);
  expect(environmentSection(root, { probe: clean, now })).toContain("on branch main, clean.");
  const s = environmentSection(root, { probe: clean, now, git: false, checks: ["make check"] });
  expect(s).not.toContain("Git:");
  expect(s).toContain("- Installed: go 1.23.2.");
  expect(s).toContain("niti checks your changes with: make check.");
});

test("nothing found and nothing to probe still gives a valid block", () => {
  const root = mkdtempSync(join(tmpdir(), "niti-env-"));
  const s = environmentSection(root, { probe: () => undefined, now, git: false });
  expect(s).toStartWith("\n\nEnvironment (a snapshot from when this session started):\n- Date: 2026-11-29.");
  expect(s).toContain("Not installed: node, bun, python3.");
});
