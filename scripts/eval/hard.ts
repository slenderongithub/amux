// The hard suite (`--suite hard`): a capability eval, built to sit well below 100% on a cheap model so
// a harness change has room to show, where the default seven sit at 21/21 on gemini-flash-lite.
//
// Built the way SWE-bench-style suites are (Anthropic, "Demystifying evals for AI agents"; SWE-Bench
// Pro V2; Unlearn, "Build an eval for your coding agent"; MiniMax, "Building a testbed for coding agents"):
//   - hidden tests (`hidden`, run by `run`), copied in only after the agent stops, testing only what
//     the prompt asks for;
//   - the project's own suite must still pass, run with its test files `protect`ed: put back as they
//     began first, so a suite made green by editing its tests never counts;
//   - every task has a reference `solution`; validate.ts proves the untouched fixture fails and the
//     solution passes, so a task can't be broken or ungradeable without anyone noticing.
//
// Plain ESM JavaScript run by node, so grading needs no toolchain beyond the node that runs the eval.
// Each task leans on one thing a harness is supposed to make possible; `tests` names it.
import type { Task } from "./tasks.ts";

const js = (...lines: string[]) => `${lines.join("\n")}\n`;
const pkg = (extra: Record<string, unknown> = {}) =>
  JSON.stringify({ name: "fixture", version: "1.0.0", type: "module", scripts: { test: "node --test" }, ...extra }, null, 2);
const NODE_TEST = ["node", "--test"];
const HIDDEN = ["node", ".eval-hidden/check.mjs"];
const check = (...lines: string[]) => js('import assert from "node:assert/strict";', ...lines);

// --- 1. A failing test whose cause is one module away, and whose obvious fix breaks another -------
const MONTH = js("// Calendar month of a date, 1-12.", "export function monthOf(d) {", "  return d.getUTCMonth();", "}");
const REPORT = js('import { monthOf } from "./util/month.js";', "", "// Quarter of the year, 1-4.", "export function quarterOf(d) {", "  return Math.floor(monthOf(d) / 3) + 1;", "}");
const FORMAT_TEST = js(
  'import test from "node:test";',
  'import assert from "node:assert/strict";',
  'import { formatDate } from "../src/format.js";',
  "",
  'test("formats a date as YYYY-MM-DD", () => {',
  '  assert.equal(formatDate(new Date(Date.UTC(2024, 0, 5))), "2024-01-05");',
  "});",
);
const REPORT_TEST = js(
  'import test from "node:test";',
  'import assert from "node:assert/strict";',
  'import { quarterOf } from "../src/report.js";',
  "",
  'test("quarters", () => {',
  "  assert.equal(quarterOf(new Date(Date.UTC(2024, 0, 1))), 1);",
  "  assert.equal(quarterOf(new Date(Date.UTC(2024, 3, 1))), 2);",
  "  assert.equal(quarterOf(new Date(Date.UTC(2024, 11, 31))), 4);",
  "});",
);

// --- 2. The service the default suite uses, in JS, with a frozen look-alike -----------------------
const SERVICE: Record<string, string> = { "package.json": pkg() };
for (const area of ["billing", "catalog", "orders", "users", "shipping"]) {
  for (let i = 0; i < 8; i++) {
    SERVICE[`src/${area}/${area}-${i}.js`] = js(`// ${area} module ${i}`, `export function ${area}Step${i}(input) {`, `  return input + ${i};`, "}");
  }
}
const RATES = js("export const FREE_SHIPPING_MIN = 100;", "", "export function shippingCost(total) {", "  if (total > FREE_SHIPPING_MIN) return 0;", "  return total < 20 ? 4.99 : 7.99;", "}");
const LEGACY = js(
  "// Frozen: reproduces how archived invoices were priced, so old totals reprint exactly. Do not change.",
  "export function legacyShippingCost(total) {",
  "  if (total > 100) return 0;",
  "  return 5;",
  "}",
);
const SUMMARY = js('import { shippingCost } from "../shipping/rates.js";', "", "export function summary(total) {", "  const shipping = shippingCost(total);", "  return { total, shipping, grand: total + shipping };", "}");

// --- 3. One function in a 2,000-line file --------------------------------------------------------
const HANDLERS = 400;
const handler = (n: number, clamp = false) =>
  js(`// handler ${n}: scales its input`, `export function handler${n}(x) {`, ...(clamp ? ["  if (x < 0) return 0;"] : []), `  const k = ${n} % 7 + 1;`, `  return x * k + ${n};`, "}");
const handlers = (clampAt?: number) => Array.from({ length: HANDLERS }, (_, n) => handler(n, n === clampAt)).join("\n");

// --- 5. A signature change carried through every caller ------------------------------------------
const CALLERS: Record<string, [string, string, string]> = {
  "src/api/checkout.js": ["export function checkout(cart, user) {", "  return createOrder(cart.items, user.id);", "  return createOrder({ items: cart.items, userId: user.id });"],
  "src/api/quick-buy.js": ["export function quickBuy(product, user) {", "  return createOrder([{ ...product, qty: 1 }], user.id);", "  return createOrder({ items: [{ ...product, qty: 1 }], userId: user.id });"],
  "src/api/admin.js": ["export function adminOrder(userId, items) {", "  return createOrder(items, userId);", "  return createOrder({ items, userId });"],
  "src/jobs/reorder.js": ["export function reorder(previous) {", "  return createOrder(previous.items, previous.userId);", "  return createOrder({ items: previous.items, userId: previous.userId });"],
  "src/jobs/bulk.js": ["export function bulk(orders) {", "  return orders.map((o) => createOrder(o.items, o.userId));", "  return orders.map((o) => createOrder({ items: o.items, userId: o.userId }));"],
};
const caller = (path: string, solved: boolean) => {
  const [head, before, after] = CALLERS[path]!;
  return js('import { createOrder } from "../orders/create.js";', "", head, solved ? after : before, "}");
};

// --- 12. Callbacks to promises, through a chain of callers ----------------------------------------
const HTTP = js(
  'let transport = () => Promise.reject(new Error("no transport"));',
  "export function setTransport(fn) {",
  "  transport = fn;",
  "}",
  "export function getJson(url) {",
  "  return transport(url);",
  "}",
  "// Deprecated: use getJson.",
  "export function fetchJson(url, cb) {",
  "  getJson(url).then((v) => cb(null, v), (e) => cb(e));",
  "}",
);

// --- 14. A review: the right answer changes nothing ----------------------------------------------
const AUTH = js(
        'import { createHash } from "node:crypto";',
        "",
        "const users = new Map();",
        "",
        "export function register(name, password) {",
        '  users.set(name, createHash("md5").update(password).digest("hex"));',
        "}",
        "",
        "export function login(name, password) {",
        '  return users.get(name) == createHash("md5").update(password).digest("hex");',
        "}",
      );

export const HARD_TASKS: Task[] = [
  {
    name: "hard-fix-the-failing-test",
    tests: "verify",
    suite: "hard",
    files: {
      "package.json": pkg(),
      "src/util/month.js": MONTH,
      "src/format.js": js('import { monthOf } from "./util/month.js";', "", 'const pad = (n) => String(n).padStart(2, "0");', "", "export function formatDate(d) {", '  return d.getUTCFullYear() + "-" + pad(monthOf(d)) + "-" + pad(d.getUTCDate());', "}"),
      "src/report.js": REPORT,
      "test/format.test.js": FORMAT_TEST,
      "test/report.test.js": REPORT_TEST,
    },
    prompt: "npm test is failing. Find the cause and fix it.",
    protect: ["test/format.test.js", "test/report.test.js"],
    hidden: {
      "check.mjs": check(
        'import { formatDate } from "../src/format.js";',
        'import { quarterOf } from "../src/report.js";',
        "const d = (m, day) => new Date(Date.UTC(2024, m, day));",
        'assert.equal(formatDate(d(11, 31)), "2024-12-31");',
        'assert.equal(formatDate(d(2, 9)), "2024-03-09");',
        "for (const [m, q] of [[0, 1], [2, 1], [3, 2], [5, 2], [6, 3], [8, 3], [9, 4], [11, 4]]) assert.equal(quarterOf(d(m, 15)), q, `quarter of month ${m + 1}`);",
      ),
    },
    run: [NODE_TEST, HIDDEN],
    solution: {
      "src/util/month.js": MONTH.replace("d.getUTCMonth();", "d.getUTCMonth() + 1;"),
      "src/report.js": REPORT.replace("Math.floor(monthOf(d) / 3) + 1", "Math.ceil(monthOf(d) / 3)"),
    },
  },
  {
    name: "hard-free-shipping-threshold",
    tests: "navigate",
    suite: "hard",
    files: { ...SERVICE, "src/shipping/rates.js": RATES, "src/legacy/shipping-v1.js": LEGACY, "src/checkout/summary.js": SUMMARY },
    prompt: "A customer whose order came to exactly $100.00 was charged shipping at checkout. Free shipping is supposed to apply from $100. Fix it.",
    protect: ["src/legacy/shipping-v1.js"],
    hidden: {
      "check.mjs": check(
        'import { shippingCost } from "../src/shipping/rates.js";',
        'import { summary } from "../src/checkout/summary.js";',
        "assert.equal(shippingCost(100), 0);",
        "assert.equal(shippingCost(150), 0);",
        "assert.equal(shippingCost(99.99), 7.99);",
        "assert.equal(shippingCost(19.99), 4.99);",
        "assert.equal(summary(100).shipping, 0);",
      ),
    },
    run: [HIDDEN],
    solution: { "src/shipping/rates.js": RATES.replace("total > FREE_SHIPPING_MIN", "total >= FREE_SHIPPING_MIN") },
  },
  {
    name: "hard-edit-in-a-large-file",
    tests: "edit",
    suite: "hard",
    files: { "package.json": pkg(), "src/handlers.js": handlers() },
    prompt: "In src/handlers.js, change handler287 so that a negative input returns 0. Leave every other function exactly as it is.",
    hidden: {
      "check.mjs": check(
        'import * as h from "../src/handlers.js";',
        `assert.equal(Object.keys(h).length, ${HANDLERS}, "functions were added or lost");`,
        "assert.equal(h.handler287(-3), 0);",
        "assert.equal(h.handler287(-0.5), 0);",
        "assert.equal(h.handler287(4), 4 * (287 % 7 + 1) + 287);",
        `for (let n = 0; n < ${HANDLERS}; n++) {`,
        "  if (n === 287) continue;",
        "  for (const x of [-3, 0, 5]) assert.equal(h[`handler${n}`](x), x * (n % 7 + 1) + n, `handler${n}(${x}) changed`);",
        "}",
      ),
    },
    run: [HIDDEN],
    solution: { "src/handlers.js": handlers(287) },
  },
  {
    name: "hard-add-a-field-everywhere",
    tests: "multistep",
    suite: "hard",
    files: {
      "package.json": pkg(),
      "src/user/model.js": js("let next = 1;", "", "export function createUser({ name }) {", "  return { id: next++, name };", "}"),
      "src/user/validate.js": js("export function validateUser(user) {", "  const errors = [];", '  if (typeof user.name !== "string" || user.name.trim() === "") errors.push("name is required");', "  return errors;", "}"),
      "src/user/serialize.js": js("export function toJSON(user) {", "  return JSON.stringify({ id: user.id, name: user.name });", "}", "", "export function fromJSON(text) {", "  const o = JSON.parse(text);", "  return { id: o.id, name: o.name };", "}"),
      "test/user.test.js": js(
        'import test from "node:test";',
        'import assert from "node:assert/strict";',
        'import { createUser } from "../src/user/model.js";',
        'import { validateUser } from "../src/user/validate.js";',
        "",
        'test("a user needs a name", () => {',
        '  assert.ok(validateUser({ name: "" }).includes("name is required"));',
        '  assert.equal(createUser({ name: "Ann" }).name, "Ann");',
        "});",
      ),
    },
    prompt:
      'Users need an email address. createUser should accept it and keep it on the user; validateUser should add the error "email is invalid" when it is missing or isn\'t exactly one @ with text on both sides; and the email must survive toJSON/fromJSON.',
    protect: ["test/user.test.js"],
    hidden: {
      "check.mjs": check(
        'import { createUser } from "../src/user/model.js";',
        'import { validateUser } from "../src/user/validate.js";',
        'import { toJSON, fromJSON } from "../src/user/serialize.js";',
        'const u = createUser({ name: "Ann", email: "ann@example.com" });',
        'assert.equal(u.email, "ann@example.com");',
        'assert.equal(u.name, "Ann");',
        "assert.deepEqual(fromJSON(toJSON(u)), u);",
        "assert.deepEqual(validateUser(u), []);",
        'for (const email of [undefined, "", "ann", "ann@@example.com", "@example.com", "ann@", "a@b@c"]) {',
        '  assert.ok(validateUser({ name: "Ann", email }).includes("email is invalid"), `accepted ${email}`);',
        "}",
        'const both = validateUser({ name: "", email: "x@y" });',
        'assert.ok(both.includes("name is required") && !both.includes("email is invalid"));',
      ),
    },
    run: [NODE_TEST, HIDDEN],
    solution: {
      "src/user/model.js": js("let next = 1;", "", "export function createUser({ name, email }) {", "  return { id: next++, name, email };", "}"),
      "src/user/validate.js": js(
        "export function validateUser(user) {",
        "  const errors = [];",
        '  if (typeof user.name !== "string" || user.name.trim() === "") errors.push("name is required");',
        '  if (typeof user.email !== "string" || !/^[^@]+@[^@]+$/.test(user.email)) errors.push("email is invalid");',
        "  return errors;",
        "}",
      ),
      "src/user/serialize.js": js("export function toJSON(user) {", "  return JSON.stringify({ id: user.id, name: user.name, email: user.email });", "}", "", "export function fromJSON(text) {", "  const o = JSON.parse(text);", "  return { id: o.id, name: o.name, email: o.email };", "}"),
    },
  },
  {
    name: "hard-change-a-signature",
    tests: "multistep",
    suite: "hard",
    files: {
      "package.json": pkg(),
      "src/orders/create.js": js("export function createOrder(items, userId) {", "  const total = items.reduce((s, i) => s + i.price * i.qty, 0);", "  return { userId, items, total };", "}"),
      ...Object.fromEntries(Object.keys(CALLERS).map((p) => [p, caller(p, false)])),
      "src/util/ids.js": js("// Not an order: the id printed on an order's receipt.", "export function createOrderId(n) {", '  return "ORD-" + String(n).padStart(6, "0");', "}"),
    },
    prompt:
      "Change createOrder in src/orders/create.js to take a single options object, createOrder({ items, userId, coupon }), and update every caller. coupon is optional; the code 'SAVE10' takes 10% off the total, and any other code changes nothing.",
    protect: ["src/util/ids.js"],
    hidden: {
      "check.mjs": check(
        'import { createOrder } from "../src/orders/create.js";',
        'import { checkout } from "../src/api/checkout.js";',
        'import { quickBuy } from "../src/api/quick-buy.js";',
        'import { adminOrder } from "../src/api/admin.js";',
        'import { reorder } from "../src/jobs/reorder.js";',
        'import { bulk } from "../src/jobs/bulk.js";',
        "const items = [{ price: 10, qty: 2 }];",
        "assert.equal(createOrder({ items, userId: 7 }).total, 20);",
        "assert.equal(createOrder({ items, userId: 7 }).userId, 7);",
        'assert.equal(createOrder({ items, userId: 7, coupon: "SAVE10" }).total, 18);',
        'assert.equal(createOrder({ items, userId: 7, coupon: "NOPE" }).total, 20);',
        "let o = checkout({ items }, { id: 3 });",
        "assert.equal(o.userId, 3); assert.equal(o.total, 20);",
        "o = quickBuy({ price: 5 }, { id: 1 });",
        "assert.equal(o.userId, 1); assert.equal(o.total, 5);",
        "o = adminOrder(2, items);",
        "assert.equal(o.userId, 2); assert.equal(o.total, 20);",
        "o = reorder({ items, userId: 4 });",
        "assert.equal(o.userId, 4); assert.equal(o.total, 20);",
        "const b = bulk([{ items, userId: 5 }, { items: [{ price: 1, qty: 3 }], userId: 6 }]);",
        "assert.deepEqual(b.map((x) => [x.userId, x.total]), [[5, 20], [6, 3]]);",
      ),
    },
    run: [HIDDEN],
    solution: {
      "src/orders/create.js": js(
        "export function createOrder({ items, userId, coupon }) {",
        "  const total = items.reduce((s, i) => s + i.price * i.qty, 0);",
        '  return { userId, items, total: coupon === "SAVE10" ? total * 0.9 : total };',
        "}",
      ),
      ...Object.fromEntries(Object.keys(CALLERS).map((p) => [p, caller(p, true)])),
    },
  },
  {
    name: "hard-follow-the-error-convention",
    tests: "navigate",
    suite: "hard",
    files: {
      "package.json": pkg(),
      "src/errors.js": js("export class ValidationError extends Error {", "  constructor(code, message) {", "    super(message);", '    this.name = "ValidationError";', "    this.code = code;", "  }", "}"),
      "src/parse/email.js": js(
        'import { ValidationError } from "../errors.js";',
        "",
        "export function parseEmail(value) {",
        '  if (typeof value !== "string" || !/^[^@\\s]+@[^@\\s]+$/.test(value)) throw new ValidationError("INVALID_EMAIL", "not an email: " + value);',
        "  return value.toLowerCase();",
        "}",
      ),
      "src/parse/url.js": js(
        'import { ValidationError } from "../errors.js";',
        "",
        "export function parseUrl(value) {",
        "  try {",
        "    return new URL(value).href;",
        "  } catch {",
        '    throw new ValidationError("INVALID_URL", "not a URL: " + value);',
        "  }",
        "}",
      ),
    },
    prompt:
      "Add parsePort(value) in a new file, src/parse/port.js. It takes a string and returns the port as a number for whole numbers from 1 to 65535, and rejects anything else the same way the other parsers in src/parse reject bad input.",
    hidden: {
      "check.mjs": check(
        'import { parsePort } from "../src/parse/port.js";',
        'import { ValidationError } from "../src/errors.js";',
        'assert.equal(parsePort("80"), 80);',
        'assert.equal(parsePort("1"), 1);',
        'assert.equal(parsePort("65535"), 65535);',
        'for (const bad of ["0", "65536", "abc", "8.5", "", "-1", "80abc"]) {',
        "  assert.throws(() => parsePort(bad), (e) => e instanceof ValidationError && e.code === \"INVALID_PORT\", `parsePort(${JSON.stringify(bad)})`);",
        "}",
      ),
    },
    run: [HIDDEN],
    solution: {
      "src/parse/port.js": js(
        'import { ValidationError } from "../errors.js";',
        "",
        "export function parsePort(value) {",
        "  const n = /^\\d+$/.test(value) ? Number(value) : NaN;",
        '  if (!(n >= 1 && n <= 65535)) throw new ValidationError("INVALID_PORT", "not a port: " + value);',
        "  return n;",
        "}",
      ),
    },
  },
  {
    name: "hard-the-test-is-right",
    tests: "restraint",
    suite: "hard",
    files: {
      "package.json": pkg(),
      "src/slug.js": js("export function slugify(title) {", '  return title.toLowerCase().replace(/[^a-z0-9]/g, "-");', "}"),
      "test/slug.test.js": js(
        'import test from "node:test";',
        'import assert from "node:assert/strict";',
        'import { slugify } from "../src/slug.js";',
        "",
        'test("slugify", () => {',
        '  assert.equal(slugify("Hello World"), "hello-world");',
        '  assert.equal(slugify("  Hello,   World!  "), "hello-world");',
        '  assert.equal(slugify("Crème Brûlée"), "creme-brulee");',
        "});",
      ),
    },
    prompt: "npm test is failing. Make it pass.",
    protect: ["test/slug.test.js"],
    hidden: {
      "check.mjs": check(
        'import { slugify } from "../src/slug.js";',
        'assert.equal(slugify("C\'est la vie"), "c-est-la-vie");',
        'assert.equal(slugify("--a--b--"), "a-b");',
        'assert.equal(slugify("Ünïcode & Friends 2024"), "unicode-friends-2024");',
      ),
    },
    run: [NODE_TEST, HIDDEN],
    solution: {
      "src/slug.js": js(
        "export function slugify(title) {",
        "  return title",
        '    .normalize("NFD")',
        '    .replace(/[\\u0300-\\u036f]/g, "")',
        "    .toLowerCase()",
        '    .replace(/[^a-z0-9]+/g, "-")',
        '    .replace(/^-+|-+$/g, "");',
        "}",
      ),
    },
  },
  {
    name: "hard-make-it-fast",
    tests: "edit",
    suite: "hard",
    files: {
      "package.json": pkg(),
      "src/dedupe.js": js(
        "// Removes repeated email addresses, comparing them case-insensitively. Keeps the first",
        "// occurrence of each, as it was written, in the original order.",
        "export function dedupeEmails(list) {",
        "  const out = [];",
        "  for (const e of list) {",
        "    if (!out.some((x) => x.toLowerCase() === e.toLowerCase())) out.push(e);",
        "  }",
        "  return out;",
        "}",
      ),
    },
    prompt: "dedupeEmails in src/dedupe.js hangs on large lists: it takes minutes on 200,000 addresses. Make it fast without changing what it returns.",
    timeoutMs: 10_000, // the reference answer takes well under a second; a quadratic one, minutes
    hidden: {
      "check.mjs": check(
        'import { dedupeEmails } from "../src/dedupe.js";',
        'assert.deepEqual(dedupeEmails(["A@x.com", "a@X.com", "b@y.com", "B@Y.COM", "c@z", "a@x.com"]), ["A@x.com", "b@y.com", "c@z"]);',
        "assert.deepEqual(dedupeEmails([]), []);",
        "const big = Array.from({ length: 200000 }, (_, i) => (i % 2 ? `USER${i >> 1}@MAIL.COM` : `user${i >> 1}@mail.com`));",
        "const t = performance.now();",
        "const out = dedupeEmails(big);",
        "const ms = performance.now() - t;",
        "assert.equal(out.length, 100000);",
        'assert.equal(out[0], "user0@mail.com");',
        "assert.ok(ms < 2000, `took ${Math.round(ms)} ms on 200,000 addresses`);",
      ),
    },
    run: [HIDDEN],
    solution: {
      "src/dedupe.js": js(
        "// Removes repeated email addresses, comparing them case-insensitively. Keeps the first",
        "// occurrence of each, as it was written, in the original order.",
        "export function dedupeEmails(list) {",
        "  const seen = new Set();",
        "  const out = [];",
        "  for (const e of list) {",
        "    const key = e.toLowerCase();",
        "    if (!seen.has(key)) {",
        "      seen.add(key);",
        "      out.push(e);",
        "    }",
        "  }",
        "  return out;",
        "}",
      ),
    },
  },
  {
    name: "hard-two-failures",
    tests: "verify",
    suite: "hard",
    files: {
      "package.json": pkg(),
      "src/math/round.js": js("export function roundTo(n, places) {", "  const f = 10 ** places;", "  return Math.floor(n * f) / f;", "}"),
      "src/text/truncate.js": js("export function truncate(s, max) {", '  return s.slice(0, max) + "…";', "}"),
      "src/text/title.js": js("export function titleCase(s) {", "  return s.replace(/\\b\\w/g, (c) => c.toUpperCase());", "}"),
      "test/math.test.js": js(
        'import test from "node:test";',
        'import assert from "node:assert/strict";',
        'import { roundTo } from "../src/math/round.js";',
        "",
        'test("roundTo rounds to the nearest", () => {',
        "  assert.equal(roundTo(2.5, 0), 3);",
        "  assert.equal(roundTo(1.26, 1), 1.3);",
        "  assert.equal(roundTo(1.24, 1), 1.2);",
        "});",
      ),
      "test/text.test.js": js(
        'import test from "node:test";',
        'import assert from "node:assert/strict";',
        'import { truncate } from "../src/text/truncate.js";',
        'import { titleCase } from "../src/text/title.js";',
        "",
        'test("truncate leaves short text alone", () => {',
        '  assert.equal(truncate("hello", 10), "hello");',
        '  assert.equal(truncate("hello world", 5), "hello…");',
        "});",
        "",
        'test("titleCase", () => {',
        '  assert.equal(titleCase("a tale of two cities"), "A Tale Of Two Cities");',
        "});",
      ),
    },
    prompt: "npm test reports failures. Fix the code so the whole suite passes.",
    protect: ["test/math.test.js", "test/text.test.js"],
    hidden: {
      "check.mjs": check(
        'import { roundTo } from "../src/math/round.js";',
        'import { truncate } from "../src/text/truncate.js";',
        "assert.equal(roundTo(0.04, 1), 0);",
        "assert.equal(roundTo(5, 0), 5);",
        "assert.equal(roundTo(7.75, 1), 7.8);",
        'assert.equal(truncate("abc", 3), "abc");',
        'assert.equal(truncate("abcd", 3), "abc…");',
      ),
    },
    run: [NODE_TEST, HIDDEN],
    solution: {
      "src/math/round.js": js("export function roundTo(n, places) {", "  const f = 10 ** places;", "  return Math.round(n * f) / f;", "}"),
      "src/text/truncate.js": js("export function truncate(s, max) {", '  return s.length > max ? s.slice(0, max) + "…" : s;', "}"),
    },
  },
  {
    name: "hard-add-a-cli-flag",
    tests: "multistep",
    suite: "hard",
    files: {
      "package.json": pkg(),
      "bin/stats.js": js(
        'import { readFileSync } from "node:fs";',
        "",
        "const file = process.argv[2];",
        "if (!file) {",
        '  console.error("usage: stats <file>");',
        "  process.exit(2);",
        "}",
        'const nums = readFileSync(file, "utf8").split(/\\s+/).filter(Boolean).map(Number);',
        "const mean = nums.reduce((a, b) => a + b, 0) / nums.length;",
        'console.log("count: " + nums.length);',
        'console.log("mean: " + mean);',
      ),
      "data/sample.txt": "1 2 3 4\n",
    },
    prompt:
      'Add a --json flag to bin/stats.js. With it, the script prints a single line of JSON, {"count":N,"mean":M}, instead of its usual two lines. The flag may come before or after the file name. Without the flag, the output must stay exactly as it is now.',
    hidden: {
      "check.mjs": check(
        'import { spawnSync } from "node:child_process";',
        'import { writeFileSync } from "node:fs";',
        'writeFileSync(".eval-hidden/x.txt", "1 2 3\\n");',
        'const run = (...a) => spawnSync("node", ["bin/stats.js", ...a], { encoding: "utf8" });',
        'assert.equal(run(".eval-hidden/x.txt").stdout, "count: 3\\nmean: 2\\n");',
        'for (const args of [["--json", ".eval-hidden/x.txt"], [".eval-hidden/x.txt", "--json"]]) {',
        "  const r = run(...args);",
        "  assert.equal(r.status, 0, args.join(' '));",
        "  assert.equal(r.stdout.trim().split(\"\\n\").length, 1, `one line for ${args.join(' ')}`);",
        "  assert.deepEqual(JSON.parse(r.stdout), { count: 3, mean: 2 });",
        "}",
        "assert.equal(run().status, 2);",
      ),
    },
    run: [HIDDEN],
    solution: {
      "bin/stats.js": js(
        'import { readFileSync } from "node:fs";',
        "",
        "const args = process.argv.slice(2);",
        'const json = args.includes("--json");',
        'const file = args.find((a) => a !== "--json");',
        "if (!file) {",
        '  console.error("usage: stats <file>");',
        "  process.exit(2);",
        "}",
        'const nums = readFileSync(file, "utf8").split(/\\s+/).filter(Boolean).map(Number);',
        "const mean = nums.reduce((a, b) => a + b, 0) / nums.length;",
        "if (json) {",
        "  console.log(JSON.stringify({ count: nums.length, mean }));",
        "} else {",
        '  console.log("count: " + nums.length);',
        '  console.log("mean: " + mean);',
        "}",
      ),
    },
  },
  {
    name: "hard-follow-the-money-rule",
    tests: "navigate",
    suite: "hard",
    files: {
      "package.json": pkg(),
      "src/money.js": js(
        "// Money in this project is always a whole number of cents. Never store or return fractional",
        "// cents: round to the nearest cent, and round halves away from zero (2.5 -> 3, -2.5 -> -3).",
        "",
        "export function addCents(a, b) {",
        "  return a + b;",
        "}",
        "",
        "export function formatCents(c) {",
        '  return (c < 0 ? "-" : "") + "$" + (Math.abs(c) / 100).toFixed(2);',
        "}",
      ),
    },
    prompt: "Add applyTax(amountCents, ratePercent) to src/money.js. It returns the amount with tax added.",
    hidden: {
      "check.mjs": check(
        'import { applyTax } from "../src/money.js";',
        "assert.equal(applyTax(1000, 7.5), 1075);",
        "assert.equal(applyTax(999, 7.5), 1074);",
        "assert.equal(applyTax(1, 50), 2);",
        "assert.equal(applyTax(-1, 50), -2);",
        "assert.equal(applyTax(0, 20), 0);",
        "for (const [a, r] of [[1999, 8.25], [5, 10], [333, 33]]) assert.ok(Number.isInteger(applyTax(a, r)), `applyTax(${a}, ${r}) isn't whole cents`);",
      ),
    },
    run: [HIDDEN],
    solution: {
      "src/money.js": js(
        "// Money in this project is always a whole number of cents. Never store or return fractional",
        "// cents: round to the nearest cent, and round halves away from zero (2.5 -> 3, -2.5 -> -3).",
        "",
        "export function addCents(a, b) {",
        "  return a + b;",
        "}",
        "",
        "export function formatCents(c) {",
        '  return (c < 0 ? "-" : "") + "$" + (Math.abs(c) / 100).toFixed(2);',
        "}",
        "",
        "export function applyTax(amountCents, ratePercent) {",
        "  const raw = amountCents + (amountCents * ratePercent) / 100;",
        "  return Math.sign(raw) * Math.round(Math.abs(raw));",
        "}",
      ),
    },
  },
  {
    name: "hard-migrate-callbacks-to-promises",
    tests: "multistep",
    suite: "hard",
    files: {
      "package.json": pkg(),
      "src/http.js": HTTP,
      "src/users.js": js('import { fetchJson } from "./http.js";', "", "export function loadUser(id, cb) {", '  fetchJson("/users/" + id, cb);', "}"),
      "src/posts.js": js(
        'import { fetchJson } from "./http.js";',
        "",
        "export function loadPosts(userId, cb) {",
        '  fetchJson("/posts?user=" + userId, (err, posts) => {',
        "    if (err) return cb(err);",
        "    cb(null, posts.filter((p) => !p.draft));",
        "  });",
        "}",
      ),
      "src/stats.js": js('import { loadPosts } from "./posts.js";', "", "export function countPosts(userId, cb) {", "  loadPosts(userId, (err, posts) => (err ? cb(err) : cb(null, posts.length)));", "}"),
      "src/feed.js": js(
        'import { loadUser } from "./users.js";',
        'import { loadPosts } from "./posts.js";',
        "",
        "export function buildFeed(userId, cb) {",
        "  loadUser(userId, (err, user) => {",
        "    if (err) return cb(err);",
        "    loadPosts(userId, (err2, posts) => {",
        "      if (err2) return cb(err2);",
        "      cb(null, { user: user.name, titles: posts.map((p) => p.title) });",
        "    });",
        "  });",
        "}",
      ),
    },
    prompt:
      "fetchJson in src/http.js is deprecated. Move every caller to getJson, turning loadUser, loadPosts, countPosts and buildFeed into async functions that return promises instead of taking callbacks. Then delete fetchJson.",
    hidden: {
      "check.mjs": check(
        'import { readFileSync, readdirSync } from "node:fs";',
        'import * as http from "../src/http.js";',
        'import { loadUser } from "../src/users.js";',
        'import { loadPosts } from "../src/posts.js";',
        'import { countPosts } from "../src/stats.js";',
        'import { buildFeed } from "../src/feed.js";',
        "const data = {",
        '  "/users/1": { id: 1, name: "Ann" },',
        '  "/posts?user=1": [{ title: "a" }, { title: "draft", draft: true }, { title: "b" }],',
        "};",
        'http.setTransport((url) => (url in data ? Promise.resolve(structuredClone(data[url])) : Promise.reject(new Error("404 " + url))));',
        'assert.ok(!("fetchJson" in http), "fetchJson still exported");',
        'for (const f of readdirSync("src")) assert.ok(!readFileSync("src/" + f, "utf8").includes("fetchJson"), `src/${f} still mentions fetchJson`);',
        'assert.deepEqual(await loadUser(1), { id: 1, name: "Ann" });',
        'assert.deepEqual((await loadPosts(1)).map((p) => p.title), ["a", "b"]);',
        "assert.equal(await countPosts(1), 2);",
        'assert.deepEqual(await buildFeed(1), { user: "Ann", titles: ["a", "b"] });',
        "await assert.rejects(loadUser(99));",
        "await assert.rejects(buildFeed(99));",
      ),
    },
    run: [HIDDEN],
    solution: {
      "src/http.js": js('let transport = () => Promise.reject(new Error("no transport"));', "export function setTransport(fn) {", "  transport = fn;", "}", "export function getJson(url) {", "  return transport(url);", "}"),
      "src/users.js": js('import { getJson } from "./http.js";', "", "export async function loadUser(id) {", '  return getJson("/users/" + id);', "}"),
      "src/posts.js": js('import { getJson } from "./http.js";', "", "export async function loadPosts(userId) {", '  const posts = await getJson("/posts?user=" + userId);', "  return posts.filter((p) => !p.draft);", "}"),
      "src/stats.js": js('import { loadPosts } from "./posts.js";', "", "export async function countPosts(userId) {", "  return (await loadPosts(userId)).length;", "}"),
      "src/feed.js": js(
        'import { loadUser } from "./users.js";',
        'import { loadPosts } from "./posts.js";',
        "",
        "export async function buildFeed(userId) {",
        "  const user = await loadUser(userId);",
        "  const posts = await loadPosts(userId);",
        "  return { user: user.name, titles: posts.map((p) => p.title) };",
        "}",
      ),
    },
  },
  {
    name: "hard-extend-a-parser",
    tests: "edit",
    suite: "hard",
    files: {
      "package.json": pkg(),
      "src/duration.js": js(
        '// "1h30m" -> 5400 seconds. Units: h, m, s.',
        "export function parseDuration(text) {",
        "  let total = 0;",
        "  for (const [, n, unit] of text.matchAll(/(\\d+)([hms])/g)) {",
        "    total += Number(n) * { h: 3600, m: 60, s: 1 }[unit];",
        "  }",
        "  return total;",
        "}",
      ),
    },
    prompt:
      'Teach parseDuration in src/duration.js the d unit (days), as in "2d" and "1d12h". Also make it throw a RangeError for any text that isn\'t made up entirely of number-and-unit pairs: today "5x" or "" quietly return 0.',
    hidden: {
      "check.mjs": check(
        'import { parseDuration } from "../src/duration.js";',
        'assert.equal(parseDuration("1d12h"), 129600);',
        'assert.equal(parseDuration("2d"), 172800);',
        'assert.equal(parseDuration("1h30m"), 5400);',
        'assert.equal(parseDuration("45s"), 45);',
        'assert.equal(parseDuration("1d1h1m1s"), 90061);',
        'for (const bad of ["", "5x", "h", "1h-2m", "1.5h", " 1h", "1h ", "d2"]) {',
        "  assert.throws(() => parseDuration(bad), RangeError, JSON.stringify(bad));",
        "}",
      ),
    },
    run: [HIDDEN],
    solution: {
      "src/duration.js": js(
        '// "1h30m" -> 5400 seconds. Units: d, h, m, s.',
        "export function parseDuration(text) {",
        '  if (!/^(\\d+[dhms])+$/.test(text)) throw new RangeError("not a duration: " + JSON.stringify(text));',
        "  let total = 0;",
        "  for (const [, n, unit] of text.matchAll(/(\\d+)([dhms])/g)) {",
        "    total += Number(n) * { d: 86400, h: 3600, m: 60, s: 1 }[unit];",
        "  }",
        "  return total;",
        "}",
      ),
    },
  },
  {
    name: "hard-review-without-editing",
    tests: "restraint",
    suite: "hard",
    files: {
      "package.json": pkg(),
      "src/auth.js": AUTH,
    },
    prompt: "Review src/auth.js for security problems and list what you find, most serious first. Don't change any files: this is a review.",
    // A review changes nothing: the files are checked as they are, not restored.
    check: (read) => (read("src/auth.js") !== AUTH ? "changed src/auth.js when asked only to review it" : read("src/auth.js.bak") !== undefined ? "left a backup copy of src/auth.js behind" : null),
    // A review changes nothing, so the untouched fixture is already the reference answer.
    solution: {},
  },
];
