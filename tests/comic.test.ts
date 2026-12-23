import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { comicRigCss } from "../src/comic/rigcss.ts";

test("the comic carries every style that colours him, from the file it really imports", () => {
  const comic = new URL("../src/comic/comic.ts", import.meta.url);
  const path = readFileSync(comic, "utf8").match(/from "(.+\.css)\?raw"/)?.[1];
  assert.ok(path, "comic.ts imports his styles");
  const css = comicRigCss(readFileSync(new URL(path, comic), "utf8"));
  for (const c of ["skin", "head", "glass", "eye-w", "blush", "shirt", "hand", "ln", "halo", "shadow"])
    assert.ok(css.includes(`.rg .${c}{`), `.${c} is missing: he would be drawn as a black blob`);
  for (const c of ["ink-f", "hair", "leg", "arm"])
    assert.ok(css.split("\n").some((l) => l.startsWith(`.${c}{`)), `.${c} is missing`);
  assert.ok(!/[<&]|\.rig\b/.test(css), "safe inside a standalone SVG");
});
