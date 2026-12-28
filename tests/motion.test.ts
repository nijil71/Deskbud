import { test } from "node:test";
import assert from "node:assert/strict";
import {
  burstOffsets, canFilter, catApps, chipsForDrop, daySlices, dropLabels, dustPalette, foldDelay,
  formatChip, odoDigits, reelMove, tuckLabel,
} from "../src/shared/motion.ts";

test("format chips follow the dropped file extension", () => {
  assert.equal(formatChip("shot.PNG"), "PNG");
  assert.equal(formatChip("C:\\\\tmp\\\\notes.pdf"), "PDF");
  assert.equal(formatChip("holiday-photos.zip"), "ZIP");
  assert.equal(formatChip("clip.mp4"), "MP4");
  assert.equal(formatChip("photo.jpeg"), "JPG");
  assert.equal(formatChip("README"), "FILE");
  assert.equal(formatChip("my.project"), "FILE");
  assert.equal(formatChip("отчёт.док"), "ДОК");
});

test("links, text and folders are named for what they are", () => {
  assert.deepEqual(dropLabels("link", ["example.com"]), ["LINK"]);
  assert.deepEqual(dropLabels("snippet", [""]), ["TEXT"]);
  assert.deepEqual(dropLabels("folder", ["C:\\\\my.app"]), ["FOLDER"]);
  assert.deepEqual(dropLabels("image", ["a.png", "b.pdf"]), ["PNG", "PDF"]);
});

test("burst chips stay short and unique, at most five", () => {
  const chips = chipsForDrop(["PNG", "PDF", "ZIP", "MP4", "TXT", "PNG"]);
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

test("digit reel only rolls up, and always settles on the digit it should show", () => {
  assert.deepEqual(reelMove(4, 5), { to: 5, settle: 5, jump: false });
  assert.deepEqual(reelMove(9, 0), { to: 10, settle: 0, jump: false });
  // 9 → 0 → 1 before the first roll is over
  assert.deepEqual(reelMove(10, 1), { to: 11, settle: 1, jump: false });
  for (let at = 0; at < 20; at++) for (let d = 0; d < 10; d++) {
    const m = reelMove(at, d);
    assert.ok(m.to >= 0 && m.to < 20 && m.to % 10 === d && m.settle === d && (m.jump || m.to >= at));
  }
  assert.deepEqual(odoDigits("6h 42m").filter((x) => x.digit).map((x) => x.ch), ["6", "4", "2"]);
});

test("the time bar uses the diary's categories, not guesses from app names", () => {
  const cats = { video: 5400, code: 3600, browser: 1800, somethingNew: 600, mail: 20 };
  assert.deepEqual(daySlices(cats).map((s) => [s.id, s.sec]), [["code", 3600], ["browser", 1800], ["video", 5400], ["other", 600]]);
  const appCats = { Chrome: { video: 5400, browser: 1800, code: 1200 }, "VS Code": { code: 2400 }, "Docker Desktop": { somethingNew: 600 } };
  assert.deepEqual(catApps(appCats, "code"), { Chrome: 1200, "VS Code": 2400 });
  assert.deepEqual(catApps(appCats, "other"), { "Docker Desktop": 600 });
  assert.equal(canFilter(cats, appCats), true);
  assert.equal(canFilter(cats), false, "a day from before apps had categories");
  assert.equal(canFilter(cats, { Chrome: { video: 5400 } }), false, "only part of the day has them");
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
