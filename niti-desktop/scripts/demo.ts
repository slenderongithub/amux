// Promotional pictures and recordings: the real app, filled with placeholder work (six agents,
// transcripts, a plan with dependencies, messages, a year of token history, local models —
// NITI_DESKTOP_DEMO in src/ui/demo.rs), on a throwaway project with a realistic codebase for the
// graph. Pictures are the app's own window (screencapture -l); recordings are its bounds
// (screencapture -v -R), converted to MP4. Nothing reaches a model; none of your state is touched.
//   cargo build && bun scripts/demo.ts [out-dir]      (default ~/Downloads/niti-promo)
import { mkdirSync, writeFileSync, existsSync, rmSync, renameSync } from "node:fs";
import { dirname, join } from "node:path";
import { homedir } from "node:os";
import { fixture } from "../../niti-app/scripts/fixture";

const out = process.argv[2] ?? join(homedir(), "Downloads/niti-promo");
mkdirSync(join(out, "photos"), { recursive: true });
mkdirSync(join(out, "videos"), { recursive: true });
const winid = join(import.meta.dir, "../target/winid");
if (!existsSync(winid)) {
  const r = Bun.spawnSync(["clang", "-framework", "CoreGraphics", "-framework", "CoreFoundation", "-o", winid, join(import.meta.dir, "winid.c")]);
  if (r.exitCode !== 0) throw new Error(`building winid failed: ${r.stderr}`);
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
  env: { ...process.env, ...fx.env, NITI_DESKTOP_PREFS: join(fx.state, "desktop.json"), NITI_DESKTOP_DEMO: "1" },
  stdin: "pipe",
  stdout: "pipe",
  stderr: "pipe",
});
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
      const b = bounds();
      if (b) {
        const mov = join(out, "videos", `${name}.mov`);
        rmSync(mov, { force: true });
        const rec = Bun.spawn(["screencapture", "-x", "-v", `-V${secs}`, `-R${b.x},${b.y},${b.w},${b.h}`, mov], { stdout: "ignore", stderr: "pipe" });
        recording = rec.exited;
        movs.push(mov);
        console.log(`recording ${mov} (${secs}s)`);
        await Bun.sleep(700);
      }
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

// MP4s for sharing: H.264, the window at full resolution, no audio.
for (const mov of movs) {
  if (!existsSync(mov)) {
    console.log(`missing ${mov} (screen recording permission?)`);
    continue;
  }
  const mp4 = mov.replace(/\.mov$/, ".mp4");
  const r = Bun.spawnSync(["ffmpeg", "-v", "error", "-y", "-i", mov, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18", "-preset", "slow", "-an", "-movflags", "+faststart", mp4]);
  if (r.exitCode === 0) rmSync(mov);
  console.log(r.exitCode === 0 ? `video ${mp4}` : `ffmpeg failed for ${mov}`);
}
console.log(`${photos} photos, ${movs.length} videos in ${out}`);
