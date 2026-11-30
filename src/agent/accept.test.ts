import { test, expect } from "bun:test";
import { mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { acceptWork, acceptMessage, businessName, ownPart } from "./accept.ts";

function project(files: Record<string, string>): string {
  const root = mkdtempSync(join(tmpdir(), "niti-accept-"));
  for (const [f, body] of Object.entries(files)) {
    mkdirSync(dirname(join(root, f)), { recursive: true });
    writeFileSync(join(root, f), body);
  }
  return root;
}
const failing = (r: Awaited<ReturnType<typeof acceptWork>>) => r.checks.filter((c) => !c.ok).map((c) => c.name);

const TASK = "make a stunning landing page for Bean There, a coffee shop";
const page = (body: string, head = "") => `<!doctype html><html lang="en"><head><title>Bean There</title><meta name="viewport" content="width=device-width"><link rel="stylesheet" href="styles.css">${head}</head><body>${body}</body></html>`;

const RICH_CSS =
  `:root { --espresso: #3b2416; --cream: #f6efe6; --accent: #c8743a; --sage: #7d8f69; }\n` +
  `body { font-family: 'Inter', sans-serif; background: var(--cream); color: var(--espresso); }\nh1, h2 { font-family: 'Playfair Display', serif; }\n` +
  Array.from({ length: 24 }, (_, i) => `.s${i} { padding: ${i}px; }`).join("\n") +
  `\na:hover, .btn:hover { color: var(--accent); }\n@media (max-width: 720px) { .grid { grid-template-columns: 1fr; } }\n`;

test("the coffee shop that shipped as Arial and #333 fails on every count that matters, saying where", async () => {
  const root = project({ "index.html": page("<h1>Bean There</h1><p>Fresh coffee daily.</p>"), "styles.css": "body { font-family: Arial, sans-serif; color: #333; background: #fff; }\nh1 { color: #333; }" });
  const r = await acceptWork(root, { task: TASK, written: ["index.html", "styles.css"] });
  expect(failing(r)).toEqual(["enough CSS for the design asked for", "a palette of its own", "its own fonts", "works on a phone", "hover and focus states"]);
  expect(r.checks.filter((c) => !c.ok).every((c) => c.grade === "quality")).toBe(true);
  const msg = acceptMessage(r);
  expect(msg).toContain("The page uses Arial");
  expect(msg).toContain("styles.css has no @media query");
});

test("a page with a palette, its own fonts, media queries and hover states passes", async () => {
  const root = project({ "index.html": page("<h1>Bean There</h1><p>Single-origin pour-overs on Elm Street.</p>"), "styles.css": RICH_CSS });
  const r = await acceptWork(root, { task: TASK, written: ["index.html", "styles.css"] });
  expect(failing(r)).toEqual([]);
  expect(r.ok).toBe(true);
});

test("a missing linked file, placeholder copy, the wrong name and no styling are must-fixes", async () => {
  const root = project({ "index.html": `<html><head><script src="app.js"></script></head><body><h1>Coffee Shop</h1><p>Lorem ipsum dolor. Call 123-456-7890.</p><img src="img/hero.jpg"></body></html>` });
  const r = await acceptWork(root, { task: TASK, written: ["index.html"] });
  const must = r.checks.filter((c) => !c.ok && c.grade === "must");
  expect(must.map((c) => c.name)).toEqual(["index.html: linked files exist", "index.html: real content, no placeholders", "index.html: names Bean There", "index.html: is styled"]);
  expect(must[0]!.detail).toContain("app.js, img/hero.jpg");
  expect(must[1]!.detail).toContain("Lorem ipsum");
});

test("the business name is read from the request however it's put", () => {
  expect(businessName("a landing page for Bean There, a coffee shop")).toBe("Bean There");
  expect(businessName('build a site called "Moon & Mug"')).toBe("Moon & Mug");
  expect(businessName("make a coffee shop landing page")).toBeUndefined();
  expect(businessName("create index.html\n\n(Part of the request: a site for Ridge Roasters, deployment ready)")).toBe("Ridge Roasters");
  // A teammate's output, appended by the scheduler, is not the request (a real run: the integration
  // task was told to name a shop the frontend had made up).
  expect(businessName('Check the seams.\n\n(Part of the request: make me a coffee shop landing page)\n\nContext from completed prerequisites:\n--- Output from frontend ---\nbusiness name "Ember & Oak"')).toBeUndefined();
});

test("the name check reads the page as a browser shows it", async () => {
  const root = project({ "index.html": '<!doctype html><html lang="en"><head><title>Moon &amp; Mug</title><style>body{color:#123}</style></head><body><h1>Moon &amp; Mug</h1></body></html>' });
  const r = await acceptWork(root, { task: 'build a landing page called "Moon & Mug"', written: ["index.html"] });
  expect(r.checks.find((c) => c.name.includes("names"))?.ok).toBe(true);
});

test("a server that starts in the sandbox, serves the site and answers the routes the task names passes", async () => {
  const root = project({
    "index.html": page("<h1>Bean There</h1>"),
    "styles.css": RICH_CSS,
    "package.json": JSON.stringify({ scripts: { start: "node server.js" } }),
    "server.js": `const http = require("http"); const fs = require("fs");
http.createServer((req, res) => {
  if (req.url === "/api/menu") { res.setHeader("content-type", "application/json"); return res.end('[{"name":"Flat white"}]'); }
  if (req.url === "/" ) { res.setHeader("content-type", "text/html"); return res.end(fs.readFileSync("index.html")); }
  res.statusCode = 404; res.end();
}).listen(process.env.PORT || 3000);`,
    "README.md": "Run it: `npm start`",
  });
  const r = await acceptWork(root, { task: "build server.js with a /api/menu endpoint and a start script, deployment ready", written: ["server.js", "package.json"], sandbox: true });
  expect(failing(r)).toEqual([]);
  expect(r.checks.map((c) => c.name)).toEqual(["the server starts", "the server serves the site", "the routes the task names answer", "run and deploy steps in the README"]);
}, 20_000);

test("a task that asks for an API isn't done by a server that only serves files", async () => {
  const root = project({
    "index.html": page("<h1>Bean There</h1>"),
    "package.json": JSON.stringify({ scripts: { start: "node server.js" } }),
    "server.js": `const http = require("http"); const fs = require("fs"); const path = require("path");
http.createServer((req, res) => fs.readFile(path.join(__dirname, req.url === "/" ? "index.html" : req.url), (e, b) => { res.statusCode = e ? 404 : 200; res.end(b); })).listen(process.env.PORT || 3000);`,
  });
  const r = await acceptWork(root, { task: "create server.js (APIs for menu, contact) and package.json (start script)", written: ["server.js", "package.json"], sandbox: true });
  expect(failing(r)).toEqual(["the API the task asks for"]);
}, 20_000);

test("a page task isn't checked for a server its teammate owns, even when its words mention the API", async () => {
  const root = project({ "index.html": page("<h1>Bean There</h1><script src=\"script.js\"></script>"), "styles.css": RICH_CSS, "script.js": `fetch("/api/menu")` });
  const task = "create index.html and script.js that loads the menu from the API\n\nTeammates' files: backend owns server.js, package.json\n\n(Part of the request: a site for Bean There, deployment ready)";
  const r = await acceptWork(root, { task, written: ["index.html", "script.js"] });
  expect(r.checks.some((c) => /server/.test(c.name))).toBe(false);
});

test("a page served as written passes, whatever its markup; another page doesn't", async () => {
  const server = (body: string) => `require("http").createServer((q, s) => s.end(${JSON.stringify(body)})).listen(process.env.PORT || 3000);`;
  for (const [served, ok] of [["<h1>Bean There</h1>\n", true], ["<!doctype html><title>It works</title>", false]] as const) {
    const root = project({ "index.html": "<h1>Bean There</h1>\n", "package.json": JSON.stringify({ scripts: { start: "node server.js" } }), "server.js": server(served) });
    const r = await acceptWork(root, { task: "build server.js", written: ["server.js"], sandbox: true });
    expect(r.checks.find((c) => c.name === "the server serves the site")?.ok).toBe(ok);
  }
}, 20_000);

test("another app already on the port the code names isn't graded as the project's server", async () => {
  // A dev server of the user's own on the port the code falls back to, answering a different page
  // and 404 for the API; the project's server takes a moment to start, so the decoy answers first.
  const decoy = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: (r) => (new URL(r.url).pathname === "/" ? new Response("<!doctype html><title>Someone else's app</title>") : new Response("no", { status: 404 })) });
  try {
    const server = `const fs = require("fs");
setTimeout(() => require("http").createServer((q, s) => {
  if (q.url === "/api/menu") { s.setHeader("content-type", "application/json"); return s.end("[]"); }
  s.end(fs.readFileSync(__dirname + "/index.html"));
}).listen(process.env.PORT || ${decoy.port}), 700);`;
    const root = project({ "index.html": "<!doctype html><title>Bean There</title><h1>Bean There</h1>\n", "package.json": JSON.stringify({ scripts: { start: "node server.js" } }), "server.js": server });
    const r = await acceptWork(root, { task: "build server.js with a /api/menu endpoint", written: ["server.js", "package.json"], sandbox: true });
    expect(r.checks.find((c) => c.name === "the server serves the site")?.ok).toBe(true);
    expect(r.checks.filter((c) => !c.ok).map((c) => c.name)).toEqual([]);
  } finally {
    decoy.stop(true);
  }
}, 20_000);

test("a server that crashes is a must-fix with its own error, and a missing module says how to fix it", async () => {
  const root = project({ "package.json": JSON.stringify({ scripts: { start: "node server.js" } }), "server.js": `const express = require("express-not-installed"); express().listen(process.env.PORT);` });
  const r = await acceptWork(root, { task: "build the API server", written: ["server.js"] });
  const c = r.checks.find((x) => x.name === "the server starts")!;
  expect(c.ok).toBe(false);
  expect(c.detail).toContain("exited");
  expect(c.detail).toContain("npm install");
}, 20_000);

test("integration: the page's requests are matched against the server's routes", async () => {
  const root = project({
    "index.html": page("<h1>Bean There</h1><script src=\"app.js\"></script>"),
    "styles.css": RICH_CSS,
    "app.js": `fetch("/api/menu").then(r => r.json()); fetch("/api/orders", { method: "POST" });`,
    "server.js": `const express = require("express"); const app = express(); app.get("/api/menu", (q, s) => s.json([])); app.listen(process.env.PORT || 3000);`,
  });
  const task = `Check that the parts your teammates built fit together, and fix what doesn't.\n\n(Part of the request: ${TASK})`;
  const r = await acceptWork(root, { task, written: [] });
  const c = r.checks.find((x) => x.name === "the page's requests match the server's routes")!;
  expect(c.ok).toBe(false);
  expect(c.detail).toContain("/api/orders");
}, 20_000);

test("a frontend part of a deployable request isn't asked for the server — that's the backend's part", async () => {
  const task = `create index.html and styles.css\n\n(Part of the request: ${TASK}, end-to-end deployment ready)`;
  expect(ownPart(task)).toBe("create index.html and styles.css");
  const root = project({ "index.html": page("<h1>Bean There</h1><script src=\"script.js\"></script>"), "styles.css": RICH_CSS, "script.js": "console.log(1)" });
  const r = await acceptWork(root, { task, written: ["index.html", "styles.css", "script.js"] });
  expect(r.checks.some((c) => /server|README/.test(c.name))).toBe(false);
  expect(r.ok).toBe(true);
});

test("briefs: a task gets the ones its own part calls for, and a project can rewrite one", async () => {
  const { briefsFor, withBriefs } = await import("./briefs.ts");
  const goal = "a stunning landing page for Bean There, end-to-end deployment ready";
  expect(briefsFor(`create index.html and styles.css\n\n(Part of the request: ${goal})`).map((b) => b.name)).toEqual(["web-page"]);
  expect(briefsFor(`build server.js with the menu API and package.json\n\n(Part of the request: ${goal})`).map((b) => b.name)).toEqual(["server-api"]);
  expect(briefsFor(`${goal}\n\nYour part: making it deployable: a start script, the server`).map((b) => b.name)).toEqual(["server-api", "deploy"]);
  // The pages' builder gets no server brief when the server is a teammate's, however it mentions the API.
  expect(briefsFor(`create script.js that loads the menu from the API\n\nTeammates' files: backend owns server.js\n\n(Part of the request: ${goal})`).map((b) => b.name)).toEqual([]);
  expect(briefsFor("rename the variable x to count")).toEqual([]);
  // A route module in an existing app is not a request for a server.
  expect(briefsFor("Add a comments route that works the same way as the others, and make sure it is exported alongside them.")).toEqual([]);
  const root = project({ ".niti/skills/web-page/SKILL.md": "---\nname: web-page\ndescription: ours\n---\nUse our brand kit: --ink #111, Söhne." });
  expect(withBriefs("restyle the landing page", root)).toContain("Use our brand kit");
  expect(withBriefs("restyle the landing page", root)).not.toContain("Google Fonts");
});

// The site, server and deploy briefs, and the demand for a startable server, are about making one.
test("a fix or a rename in an existing project gets no build briefs and isn't asked for a server", async () => {
  const { briefsFor } = await import("./briefs.ts");
  const app = project({ "package.json": "{}", "src/api/clients.js": "export const getClient = () => 1;\n", "src/clients/index.js": "export const x = 1;\n" });
  const rename = 'Rename clients to customers: move src/api/clients.js to src/api/customers.js; the API results use the key customer.';
  expect(briefsFor(rename)).toEqual([{ name: "server-api", text: expect.any(String) }]); // no project to go by
  expect(briefsFor(rename, app)).toEqual([]);
  // "page" of results and "npm start" are not a site and a new server.
  expect(briefsFor("GET /api/items?page=2 skips items (npm start runs the server). Find the cause and fix it.", app)).toEqual([]);
  // Asked to make one, or nothing there yet: the briefs apply.
  expect(briefsFor("Add a page that lists the customers, served by the API", app).map((b) => b.name)).toEqual(["web-page", "server-api"]);
  expect(briefsFor("A REST API for todos", project({ "README.md": "todo" })).map((b) => b.name)).toEqual(["server-api"]);
  // The rename wrote code but no server: nothing demands one.
  writeFileSync(join(app, "src/api/customers.js"), "export const getCustomer = () => 1;\n");
  const r = await acceptWork(app, { task: rename, written: ["src/api/customers.js"] });
  expect(r.checks.some((c) => c.name === "a server that starts")).toBe(false);
  // A rename that moved and rewrote every file is still a change to an existing project: what the
  // project held when the task started decides, not which files this run happened to write.
  const moved = project({ "package.json": "{}", "src/api/customers.js": "export const getCustomer = () => 1;\n", "src/customers/index.js": "export const x = 1;\n" });
  const all = ["src/api/customers.js", "src/customers/index.js"];
  expect((await acceptWork(moved, { task: rename, written: all, hadCode: true })).checks.some((c) => c.name === "a server that starts")).toBe(false);
  expect((await acceptWork(moved, { task: rename, written: all })).checks.some((c) => c.name === "a server that starts")).toBe(true); // the old guess
  // And a server the agent wrote anyway isn't then held to an API the task never asked for.
  writeFileSync(join(moved, "server.js"), 'import http from "node:http";\nhttp.createServer((q, s) => s.end("ok")).listen(process.env.PORT ?? 3000);\n');
  const withServer = await acceptWork(moved, { task: rename, written: [...all, "server.js"], hadCode: true });
  expect(withServer.checks.some((c) => c.name === "the API the task asks for")).toBe(false);
});

test("a contact form's 'Your name' label is real copy, not a placeholder", async () => {
  const root = project({ "index.html": page('<h1>Bean There</h1><form><label>Your name <input name="name" placeholder="Jane"></label><label>Your email <input type="email"></label></form>'), "styles.css": RICH_CSS });
  const r = await acceptWork(root, { task: TASK, written: ["index.html", "styles.css"] });
  expect(r.checks.find((c) => c.name.includes("no placeholders"))!.ok).toBe(true);
  const stand = project({ "index.html": page("<h1>Bean There</h1><footer>© Your Company Name</footer>"), "styles.css": RICH_CSS });
  expect((await acceptWork(stand, { task: TASK, written: ["index.html"] })).checks.find((c) => c.name.includes("no placeholders"))!.ok).toBe(false);
});

test("the acceptance checks' file list never goes into a directory filegraph.ts ignores", async () => {
  const { projectFiles } = await import("./accept.ts");
  const root = mkdtempSync(join(tmpdir(), "niti-accept-"));
  for (const d of ["src", "niti-desktop/src", "coverage", "target"]) mkdirSync(join(root, d), { recursive: true });
  for (const f of ["src/a.js", "niti-desktop/src/b.js", "coverage/c.js", "target/d.js"]) writeFileSync(join(root, f), "");
  expect(projectFiles(root, [".js"])).toEqual(["src/a.js"]);
});

test("tests that passed when the task started and fail now are a must-fix, with the failure", async () => {
  const root = mkdtempSync(join(tmpdir(), "niti-accept-"));
  writeFileSync(join(root, "package.json"), JSON.stringify({ name: "x", type: "module", scripts: { test: "node --test" } }));
  writeFileSync(join(root, "sum.js"), "export const sum = (a, b) => a + b;\n");
  writeFileSync(join(root, "sum.test.js"), 'import { test } from "node:test";\nimport assert from "node:assert";\nimport { sum } from "./sum.js";\ntest("adds", () => assert.equal(sum(2, 3), 5));\n');
  const tests = { name: "npm test", command: "npm", args: ["test"] };
  const green = await acceptWork(root, { task: "fix the sum", written: ["sum.js"], tests });
  expect(green.checks.find((c) => c.name === "the project's tests still pass")?.ok).toBe(true);
  writeFileSync(join(root, "sum.js"), "export const sum = (a, b) => a - b;\n");
  const red = await acceptWork(root, { task: "fix the sum", written: ["sum.js"], tests });
  const c = red.checks.find((x) => x.name === "the project's tests still pass")!;
  expect(c.ok).toBe(false);
  expect(c.grade).toBe("must");
  expect(c.detail).toContain("`npm test` passed before you started and fails now");
  // Without a baseline (none, or the tests already failed), nothing is asked of them.
  expect((await acceptWork(root, { task: "fix the sum", written: ["sum.js"] })).checks.some((x) => x.name === "the project's tests still pass")).toBe(false);
});
