// The visual tour: the real app on a throwaway project and the scripted model, photographed at
// every state worth seeing (NITI_DESKTOP_TOUR in ui/harness.rs prints `SHOT <name>` and waits).
// Pictures land in the folder given (default: /tmp/niti-tour). Each one is the app's own window,
// captured with screencapture -l, so nothing else on screen is recorded.
//   cargo build && bun scripts/tour.ts [out-dir]
import { mkdirSync, existsSync } from "node:fs";
import { join } from "node:path";
import { fixture } from "../../niti-app/scripts/fixture";

const out = process.argv[2] ?? "/tmp/niti-tour";
mkdirSync(out, { recursive: true });
const winid = join(import.meta.dir, "../target/winid");
if (!existsSync(winid)) {
  const r = Bun.spawnSync(["clang", "-framework", "CoreGraphics", "-framework", "CoreFoundation", "-o", winid, join(import.meta.dir, "winid.c")]);
  if (r.exitCode !== 0) throw new Error(`building winid failed: ${r.stderr}`);
}

const fx = await fixture();
const bin = join(import.meta.dir, "../target/debug/niti-desktop");
const app = Bun.spawn([bin, fx.project], {
  env: { ...process.env, ...fx.env, NITI_DESKTOP_PREFS: join(fx.state, "desktop.json"), NITI_DESKTOP_TOUR: "1" },
  stdin: "pipe",
  stdout: "pipe",
  stderr: "pipe",
});
const timer = setTimeout(() => app.kill(), 240_000);
let n = 0;
const reader = app.stdout.getReader();
let buf = "";
for (;;) {
  const { value, done } = await reader.read();
  if (done) break;
  buf += new TextDecoder().decode(value);
  let i;
  while ((i = buf.indexOf("\n")) >= 0) {
    const line = buf.slice(0, i);
    buf = buf.slice(i + 1);
    if (!line.startsWith("SHOT ")) {
      if (line.startsWith("SMOKE")) console.log(line);
      continue;
    }
    const name = line.slice(5).trim();
    const id = Bun.spawnSync([winid, String(app.pid)]).stdout.toString().trim();
    n++;
    const file = join(out, `${String(n).padStart(2, "0")}-${name}.png`);
    if (id) Bun.spawnSync(["screencapture", "-x", "-o", `-l${id}`, file]);
    console.log(`shot ${file}${id ? "" : " (no window found)"}`);
    app.stdin.write("\n");
    app.stdin.flush();
  }
}
clearTimeout(timer);
await app.exited;
const err = await new Response(app.stderr).text();
if (/panicked/.test(err)) console.log(err.split("\n").filter((l) => /panicked/.test(l)).slice(0, 5).join("\n"));
else if (n === 0) console.log(err.split("\n").slice(-25).join("\n"));
fx.stop();
console.log(`${n} shots in ${out}`);
