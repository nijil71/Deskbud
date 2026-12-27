import { test } from "node:test";
import assert from "node:assert/strict";
import {
  SNAP_PX, UNDO_MS,
  durationInRange, magneticSnapPoint, magneticSnapRect, normalizeHex, parseDuration,
  patientBlur, patientIdle, patientInput, scrollFade, slideDir, undoAlive, undoPush, undoRestore,
} from "../src/shared/polish.ts";

test("hex normalizer accepts #, bare digits, short form, and whitespace", () => {
  assert.equal(normalizeHex("ff4500"), "#ff4500");
  assert.equal(normalizeHex(" #FF4500 "), "#ff4500");
  assert.equal(normalizeHex("#abc"), "#aabbcc");
  assert.equal(normalizeHex("  #11223344"), "#11223344");
  assert.equal(normalizeHex("not-a-color"), null);
  assert.equal(normalizeHex("#gg0000"), null);
  assert.equal(normalizeHex(""), null);
});

test("duration parser accepts minutes, clocks, and mixed hours", () => {
  assert.equal(parseDuration("25"), 25);
  assert.equal(parseDuration("25m"), 25);
  assert.equal(parseDuration("25:00"), 25);
  assert.equal(parseDuration("1h 30m"), 90);
  assert.equal(parseDuration("  1h30m "), 90);
  assert.equal(parseDuration("90s"), 1.5);
  assert.equal(parseDuration("1:30:00"), 90);
  assert.equal(parseDuration("nope"), null);
  assert.equal(parseDuration(""), null);
  assert.equal(durationInRange(parseDuration("25"), 5, 180), true);
  assert.equal(durationInRange(parseDuration("2"), 5, 180), false);
});

test("patient validation stays quiet until blur, then clears as soon as typing fixes it", () => {
  let s = patientIdle();
  s = patientInput(s, false);
  assert.equal(s.error, "", "no error while first typing");
  s = patientBlur(s, false, "Use a hex colour like #ff4500");
  assert.equal(s.blurred, true);
  assert.equal(s.error, "Use a hex colour like #ff4500");
  s = patientInput(s, false);
  assert.equal(s.error, "Use a hex colour like #ff4500", "still wrong: keep the error");
  s = patientInput(s, true);
  assert.equal(s.error, "", "fixed while typing: clear at once");
  s = patientBlur(s, true, "Use a hex colour like #ff4500");
  assert.equal(s.error, "");
});

test("undo buffer restores a deleted item at its old index and expires", () => {
  const notes = ["a", "b", "c"];
  const slot = undoPush("b", 1, 1000);
  const without = notes.filter((n) => n !== "b");
  assert.deepEqual(without, ["a", "c"]);
  assert.deepEqual(undoRestore(without, slot), ["a", "b", "c"]);
  assert.equal(undoAlive(slot, 1000 + UNDO_MS - 1), true);
  assert.equal(undoAlive(slot, 1000 + UNDO_MS), false);
  assert.equal(undoAlive(null, 0), false);
  assert.deepEqual(undoRestore(["a"], undoPush("z", 9, 0)), ["a", "z"], "clamp past the end");
});

test("magnetic snap docks within the threshold and leaves farther points alone", () => {
  const edges = { x: [0, 1920], y: [0, 1040] };
  assert.deepEqual(magneticSnapPoint(10, 500, edges, SNAP_PX), { x: 0, y: 500 });
  assert.deepEqual(magneticSnapPoint(1910, 1030, edges, SNAP_PX), { x: 1920, y: 1040 });
  assert.deepEqual(magneticSnapPoint(40, 500, edges, SNAP_PX), { x: 40, y: 500 }, "outside threshold");
  assert.deepEqual(magneticSnapPoint(14, 20, edges, SNAP_PX), { x: 0, y: 20 }, "exactly on the threshold snaps");
  assert.deepEqual(magneticSnapPoint(15, 20, edges, SNAP_PX), { x: 15, y: 20 });

  const screen = { x: 0, y: 0, w: 1920, h: 1080 };
  const bar = { x: 0, y: 1040, w: 1920, h: 40 };
  const near = magneticSnapRect({ x: 8, y: 200, w: 200, h: 120 }, screen, [bar], SNAP_PX);
  assert.equal(near.x, 0);
  assert.equal(near.y, 200);
  const dock = magneticSnapRect({ x: 100, y: 910, w: 200, h: 120 }, screen, [bar], SNAP_PX);
  assert.equal(dock.y, 920, "bottom edge snaps to the taskbar top");
  const far = magneticSnapRect({ x: 80, y: 200, w: 200, h: 120 }, screen, [bar], SNAP_PX);
  assert.deepEqual(far, { x: 80, y: 200, w: 200, h: 120 });
});

test("scroll fade only appears on the overflowing edge", () => {
  assert.deepEqual(scrollFade(0, 200, 200), { top: 0, bottom: 0 });
  assert.deepEqual(scrollFade(0, 200, 400), { top: 0, bottom: 18 });
  assert.deepEqual(scrollFade(40, 200, 400), { top: 18, bottom: 18 });
  assert.deepEqual(scrollFade(200, 200, 400), { top: 18, bottom: 0 });
});

test("tab slides follow the direction of travel", () => {
  assert.equal(slideDir(1, 3), "forward");
  assert.equal(slideDir(4, 1), "back");
  assert.equal(slideDir(2, 2), "none");
});
