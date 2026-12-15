import assert from "node:assert/strict";
import test from "node:test";
import { fromShikiTheme } from "../tsx/themes.ts";

test("Shiki polarity follows the declared type, then the canvas", () => {
  for (const [background, type, expected] of [
    ["#000000", undefined, "#d4d4d4"],
    ["#123", undefined, "#d4d4d4"],
    ["#4baf19", undefined, "#d4d4d4"],
    ["808080", undefined, "#333333"],
    ["#fff", "Dark", "#d4d4d4"],
    ["#000", "light", "#333333"],
    ["invalid", undefined, "#333333"],
  ]) {
    const colors = { "editor.background": background };
    assert.equal(fromShikiTheme({ type, colors }).fg, expected, background);
  }
});

test("Shiki scope matching skips style-only rules and prefers an exact match", () => {
  const tokenColors = [
    { scope: "keyword", settings: {} },
    { scope: "keyword.control", settings: { foreground: "#123" } },
    { scope: ["storage, keyword", "comment.line"], settings: { foreground: "#456" } },
  ];
  const theme = fromShikiTheme({ tokenColors });
  assert.equal(theme.accent, "#456");
  assert.equal(theme.muted, "#456");
});
