// Promotional pictures and recordings: the real app, filled with placeholder work (six agents,
// transcripts, a plan with dependencies, messages, a year of token history, local models —
// NITI_DESKTOP_DEMO in src/ui/demo.rs), on a throwaway project with a realistic codebase for the
// graph. Pictures and recordings are of the app's own window only (screencapture -l, and
// scripts/wincap.swift on ScreenCaptureKit), so nothing else on screen gets in. Nothing reaches a model; none of your state is touched.
//   cargo build && bun scripts/demo.ts [out-dir] [--photos]   (default ~/Downloads/niti-promo;
//   --photos skips the recordings; --live opens the filled app, still moving, to use and record by
//   hand, and takes no pictures)
import { mkdirSync, writeFileSync, existsSync, rmSync, renameSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { homedir } from "node:os";
import { fixture } from "../../niti-app/scripts/fixture";

const photosOnly = process.argv.includes("--photos");
const live = process.argv.includes("--live");
const out = process.argv.slice(2).find((a) => !a.startsWith("--")) ?? join(homedir(), "Downloads/niti-promo");
mkdirSync(join(out, "photos"), { recursive: true });
mkdirSync(join(out, "videos"), { recursive: true });
const winid = join(import.meta.dir, "../target/winid");
if (!existsSync(winid)) {
  const r = Bun.spawnSync(["clang", "-framework", "CoreGraphics", "-framework", "CoreFoundation", "-o", winid, join(import.meta.dir, "winid.c")]);
  if (r.exitCode !== 0) throw new Error(`building winid failed: ${r.stderr}`);
}
// Recordings are of the app's window alone (ScreenCaptureKit), never a patch of the screen: a
// screen rectangle also records whatever floats above the window.
const wincap = join(import.meta.dir, "../target/wincap");
if (!existsSync(wincap)) {
  const r = Bun.spawnSync(["swiftc", "-O", "-o", wincap, join(import.meta.dir, "wincap.swift")]);
  if (r.exitCode !== 0) throw new Error(`building wincap failed: ${r.stderr}`);
}

// The same six ids as TEAM in src/ui/demo.rs.
const team = ["architect", "backend", "frontend", "tester", "reviewer", "devops"];
const fx = await fixture({ agents: team });
// The fixture's folder has a random name; the pictures show a project's.
const project = join(dirname(fx.project), "acme-api");
rmSync(project, { recursive: true, force: true });
renameSync(fx.project, project);

// A billing API's codebase, so the project graph has real structure: modules importing modules.
const mods: Record<string, string[]> = {
  "src/index.ts": ["src/api/server", "src/config", "src/lib/log"],
  "src/config.ts": ["src/lib/env"],
  "src/api/server.ts": ["src/api/router", "src/api/middleware/auth", "src/api/middleware/meter", "src/api/middleware/rate-limit", "src/lib/log"],
  "src/api/router.ts": ["src/api/routes/projects", "src/api/routes/keys", "src/api/routes/usage", "src/api/routes/invoices", "src/api/routes/webhooks", "src/api/routes/health"],
  "src/api/middleware/auth.ts": ["src/db/keys", "src/lib/errors"],
  "src/api/middleware/meter.ts": ["src/billing/meter"],
  "src/api/middleware/rate-limit.ts": ["src/lib/redis", "src/lib/errors"],
  "src/api/routes/projects.ts": ["src/db/projects", "src/lib/validate"],
  "src/api/routes/keys.ts": ["src/db/keys", "src/lib/validate", "src/lib/crypto"],
  "src/api/routes/usage.ts": ["src/billing/usage", "src/lib/validate"],
  "src/api/routes/invoices.ts": ["src/billing/invoice", "src/billing/stripe"],
  "src/api/routes/webhooks.ts": ["src/billing/stripe", "src/billing/reconcile", "src/lib/crypto"],
  "src/api/routes/health.ts": ["src/db/client", "src/lib/redis"],
  "src/billing/meter.ts": ["src/db/usage", "src/lib/clock"],
  "src/billing/usage.ts": ["src/db/usage", "src/billing/plans"],
  "src/billing/plans.ts": ["src/config"],
  "src/billing/stripe.ts": ["src/config", "src/billing/plans", "src/lib/log"],
  "src/billing/invoice.ts": ["src/billing/usage", "src/billing/stripe", "src/billing/plans"],
  "src/billing/reconcile.ts": ["src/billing/usage", "src/billing/stripe", "src/billing/alerts", "src/lib/log"],
  "src/billing/alerts.ts": ["src/billing/plans", "src/lib/mail"],
  "src/db/client.ts": ["src/config"],
  "src/db/schema.ts": ["src/db/client"],
  "src/db/keys.ts": ["src/db/schema", "src/lib/crypto"],
  "src/db/projects.ts": ["src/db/schema"],
  "src/db/usage.ts": ["src/db/schema"],
  "src/jobs/reconcile.ts": ["src/billing/reconcile", "src/lib/log"],
  "src/jobs/flush-meter.ts": ["src/billing/meter", "src/db/client"],
  "src/lib/env.ts": [],
  "src/lib/log.ts": ["src/lib/env"],
  "src/lib/errors.ts": [],
  "src/lib/validate.ts": ["src/lib/errors"],
  "src/lib/crypto.ts": [],
  "src/lib/redis.ts": ["src/config"],
  "src/lib/mail.ts": ["src/config", "src/lib/log"],
  "src/lib/clock.ts": [],
  "web/src/main.tsx": ["web/src/app"],
  "web/src/app.tsx": ["web/src/pages/projects", "web/src/pages/keys", "web/src/pages/usage", "web/src/pages/billing", "web/src/components/layout"],
  "web/src/pages/projects.tsx": ["web/src/hooks/use-api", "web/src/components/table"],
  "web/src/pages/keys.tsx": ["web/src/hooks/use-api", "web/src/components/table", "web/src/components/dialog"],
  "web/src/pages/usage.tsx": ["web/src/hooks/use-usage", "web/src/components/usage-chart", "web/src/components/stat-row", "web/src/components/usage-alert"],
  "web/src/pages/billing.tsx": ["web/src/hooks/use-api", "web/src/components/invoice-list", "web/src/components/stat-row"],
  "web/src/hooks/use-api.ts": ["web/src/lib/client"],
  "web/src/hooks/use-usage.ts": ["web/src/hooks/use-api"],
  "web/src/components/layout.tsx": ["web/src/components/nav"],
  "web/src/components/nav.tsx": [],
  "web/src/components/table.tsx": [],
  "web/src/components/dialog.tsx": [],
  "web/src/components/usage-chart.tsx": ["web/src/lib/format"],
  "web/src/components/stat-row.tsx": ["web/src/lib/format"],
  "web/src/components/usage-alert.tsx": ["web/src/hooks/use-usage"],
  "web/src/components/invoice-list.tsx": ["web/src/lib/format", "web/src/components/table"],
  "web/src/lib/client.ts": [],
  "web/src/lib/format.ts": [],
  "tests/usage.contract.test.ts": ["src/api/server", "src/billing/meter"],
  "tests/meter.test.ts": ["src/billing/meter"],
  "tests/stripe.test.ts": ["src/billing/stripe"],
  "tests/reconcile.test.ts": ["src/billing/reconcile"],
  "load/usage.js": [],
};
for (const [file, deps] of Object.entries(mods)) {
  const p = join(project, file);
  mkdirSync(dirname(p), { recursive: true });
  const rel = (to: string) => {
    const from = dirname(file).split("/");
    const parts = to.split("/");
    let i = 0;
    while (i < from.length && from[i] === parts[i]) i++;
    const up = from.length - i;
    return (up ? "../".repeat(up) : "./") + parts.slice(i).join("/");
  };
  const name = file.split("/").pop()!.replace(/\.\w+$/, "").replace(/\W/g, "_");
  writeFileSync(p, deps.map((d, k) => `import * as m${k} from "${rel(d)}";`).join("\n") + `\n\nexport const ${name} = [${deps.map((_, k) => `m${k}`).join(", ")}];\n`);
}
for (const f of ["src/a.ts", "src/b.ts"]) rmSync(join(project, f), { force: true });
Bun.spawnSync(["git", "add", "-A"], { cwd: project });
Bun.spawnSync(["git", "-c", "user.email=demo@niti.local", "-c", "user.name=demo", "commit", "-qm", "billing api"], { cwd: project });

const bin = join(import.meta.dir, "../target/debug/niti-desktop");
const app = Bun.spawn([bin, project], {
  env: { ...process.env, ...fx.env, NITI_DESKTOP_PREFS: join(fx.state, "desktop.json"), NITI_DESKTOP_DEMO: live ? "live" : photosOnly ? "photos" : "1" },
  stdin: "pipe",
  stdout: live ? "ignore" : "pipe",
  stderr: live ? "ignore" : "pipe",
});
if (live) {
  console.log("niti is open with the demo; quit it (⌘Q) when you're done.");
  await app.exited;
  fx.stop();
  process.exit(0);
}
const timer = setTimeout(() => app.kill(), 900_000);
const bounds = () => {
  const s = Bun.spawnSync([winid, "-b", String(app.pid)]).stdout.toString().trim().split(" ").map(Number);
  return s.length === 5 ? { id: s[0], x: s[1], y: s[2], w: s[3], h: s[4] } : null;
};
const ack = () => {
  app.stdin.write("\n");
  app.stdin.flush();
};
let recording: Promise<unknown> | null = null;
const movs: string[] = [];
let photos = 0;
const reader = app.stdout.getReader();
let buf = "";
for (;;) {
  const { value, done } = await reader.read();
  if (done) break;
  buf += new TextDecoder().decode(value);
  let i;
  while ((i = buf.indexOf("\n")) >= 0) {
    const line = buf.slice(0, i).trim();
    buf = buf.slice(i + 1);
    if (process.env.DEMO_DEBUG || line.startsWith("DEMO")) console.log(line);
    if (line === "SHOT" || line.startsWith("SHOT ")) {
      if (recording) await recording;
      recording = null;
      const name = line.slice(4).trim();
      const b = bounds();
      if (name && b) {
        const file = join(out, "photos", `${String(++photos).padStart(2, "0")}-${name}.png`);
        Bun.spawnSync(["screencapture", "-x", "-o", `-l${b.id}`, file]);
        console.log(`photo ${file}`);
      }
      ack();
    } else if (line.startsWith("VIDEO ")) {
      if (recording) await recording;
      const [, name, secs] = line.split(" ");
      const mp4 = join(out, "videos", `${name}.mp4`);
      const rec = Bun.spawn([wincap, String(app.pid), secs, mp4], { stdout: "ignore", stderr: "pipe" });
      recording = rec.exited;
      movs.push(mp4);
      console.log(`recording ${mp4} (${secs}s)`);
      await Bun.sleep(900);
      ack();
    }
  }
}
if (recording) await recording;
clearTimeout(timer);
await app.exited;
const err = await new Response(app.stderr).text();
if (/panicked/.test(err)) console.log(err.split("\n").filter((l) => /panicked/.test(l)).slice(0, 5).join("\n"));
else if (photos === 0) console.log(`no pictures taken; the app said:\n${err.trim().split("\n").slice(-25).join("\n")}`);
fx.stop();
rmSync(project, { recursive: true, force: true });

// macOS badges a window being captured (a purple pill over the traffic lights). That corner never
// changes, so it's put back from a still of the same appearance, taken with screencapture.
const still = (light: boolean) => readdirSync(join(out, "photos")).find((f) => f.endsWith(light ? "-session-light.png" : "-session-dark.png"));
for (const v of movs) {
  if (!existsSync(v)) {
    console.log(`missing ${v} (Screen Recording permission?)`);
    continue;
  }
  const s = still(v.includes("light"));
  if (s) {
    const tmp = v.replace(/\.mp4$/, ".tmp.mp4");
    const r = Bun.spawnSync(["ffmpeg", "-v", "error", "-y", "-i", v, "-i", join(out, "photos", s), "-filter_complex", "[1]crop=170:64:0:0[c];[0][c]overlay=0:0", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18", "-preset", "slow", "-an", "-movflags", "+faststart", tmp]);
    if (r.exitCode === 0) renameSync(tmp, v);
  }
  console.log(`video ${v}`);
}
console.log(`${photos} photos, ${movs.length} videos in ${out}`);
