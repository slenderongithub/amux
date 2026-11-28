import { test, expect } from "bun:test";
import { alpha, dark, resolveColor } from "./colors";

test("the reducer's CSS variables become the theme's colours", () => {
  expect(resolveColor(dark, "var(--agent-1)")).toBe(dark.agents[0]!);
  expect(resolveColor(dark, "var(--agent-6)")).toBe(dark.agents[5]!);
  expect(resolveColor(dark, "var(--success)")).toBe(dark.success);
  expect(resolveColor(dark, "var(--muted-foreground)")).toBe(dark.mutedForeground);
  expect(resolveColor(dark, "var(--no-such-token)")).toBe(dark.mutedForeground);
  expect(resolveColor(dark, "#123456")).toBe("#123456");
  expect(alpha("#9d8cff", 0.12)).toBe("rgba(157, 140, 255, 0.12)");
});
