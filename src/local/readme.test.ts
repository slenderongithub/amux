import { expect, test } from "bun:test";
import { cleanReadme } from "./catalog";

test("model cards lose their emoji but keep © and ™", () => {
  const md = "## 🚀 How to run it\n\nOption A — llama.cpp (recommended) 🦙\n\n⚠️ Needs a recent build. 👍🏽 Made by Acme™ ©2026.";
  expect(cleanReadme(md)).toBe("## How to run it\n\nOption A — llama.cpp (recommended) \n\nNeeds a recent build. Made by Acme™ ©2026.");
});

test("a long card ends on a whole paragraph, outside code, without a dangling heading", () => {
  const para = (n: number) => `Paragraph ${n} ${"word ".repeat(30).trim()}.`;
  const md = [para(1), para(2), "## Usage", "```bash\nllama-server -m model.gguf\n" + "flag ".repeat(200) + "\n```", para(3)].join("\n\n");
  const out = cleanReadme(md, 900);
  expect(out).toBe([para(1), para(2)].join("\n\n"));
  expect(out.endsWith("…")).toBe(false);
});
