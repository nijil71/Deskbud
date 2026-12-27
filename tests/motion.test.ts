import { test } from "node:test";
import assert from "node:assert/strict";
import {
  appCategory, burstOffsets, catTotal, chipsForDrop, digitDiff, dustPalette, foldDelay,
  formatChip, groupDayCats, odoDigits, reelMove, tuckLabel,
} from "../src/shared/motion.ts";

test("format chips follow the dropped file extension", () => {
  assert.equal(formatChip("shot.PNG"), "PNG");
  assert.equal(formatChip("C:\\\\tmp\\\\notes.pdf"), "PDF");
  assert.equal(formatChip("holiday-photos.zip"), "ZIP");
  assert.equal(formatChip("clip.mp4"), "MP4");
  assert.equal(formatChip("photo.jpeg"), "JPG");
  assert.equal(formatChip("README"), "FILE");
});

test("burst chips stay short and unique, at most five", () => {
  const chips = chipsForDrop(["a.png", "b.pdf", "c.zip", "d.mp4", "e.txt", "f.png"]);
  assert.deepEqual(chips.map((c) => c.label), ["PNG", "PDF", "ZIP", "MP4", "TXT"]);
  for (const c of chips) {
    assert.ok(Math.abs(c.dx) <= 108);
    assert.ok(c.dy < 0 && c.dy >= -42);
  }
  for (let i = 1; i < chips.length; i++) {
    assert.ok(chips[i]!.dx - chips[i - 1]!.dx >= 28, "chips keep a gap so they don't overlap");
  }
  const one = burstOffsets(["ZIP"]);
  assert.equal(one.length, 1);
  assert.equal(one[0]!.dx, 0);
});

test("digit reel: only changed columns, and 9→0 keeps rolling up", () => {
  assert.deepEqual(digitDiff("6h 42m", "6h 43m"), [4]);
  assert.deepEqual(reelMove(4, 5), { from: 4, to: 5, wrap: false });
  assert.deepEqual(reelMove(9, 0), { from: 9, to: 10, wrap: true });
  assert.deepEqual(odoDigits("6h 42m").filter((x) => x.digit).map((x) => x.ch), ["6", "4", "2"]);
});

test("category grouping adds up and names the buckets", () => {
  assert.equal(appCategory("VS Code"), "code");
  assert.equal(appCategory("Brave"), "browser");
  assert.equal(appCategory("Teams"), "teams");
  const slices = groupDayCats({ "VS Code": 120, Terminal: 60, Brave: 90, Word: 30 });
  assert.equal(catTotal(slices), 300);
  assert.deepEqual(slices.map((s) => s.id), ["code", "terminal", "browser", "office"]);
  assert.equal(slices[0]!.apps[0]![0], "VS Code");
});

test("fold stagger tucks bottom-first and opens top-first", () => {
  assert.equal(foldDelay(0, 4, true), 135);
  assert.equal(foldDelay(3, 4, true), 0);
  assert.equal(foldDelay(0, 4, false), 0);
  assert.equal(foldDelay(3, 4, false), 135);
  assert.equal(tuckLabel(1), "1 item tucked away");
  assert.equal(tuckLabel(3), "3 items tucked away");
});

test("dust palette reads live CSS variables and never invents a hex", () => {
  const cols = dustPalette((n) => ({ "--ink": "#1d1a1a", "--muted": "#6b6560", "--soft": "#e9e2d6", "--accent": "#2f7de1" }[n] ?? ""));
  assert.deepEqual(cols, ["#1d1a1a", "#6b6560", "#e9e2d6", "#2f7de1"]);
  assert.deepEqual(dustPalette(() => ""), ["currentColor"]);
});
