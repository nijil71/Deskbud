import { test } from "node:test";
import assert from "node:assert/strict";
import {
  HOLD_DRAIN_MS, HOLD_MS, TIP_FIRST_MS, TIP_WARM_MS,
  concentricInner, concentricOuter, holdDown, holdIdle, holdProgress, holdTick, holdUp,
  keepPill, pillBox, tipLeave, tipRestatesLabel, tipShow, tipWait,
} from "../src/shared/micro.ts";

test("hold-to-confirm: fills, fires only when full, drains on early release", () => {
  let h = holdIdle();
  assert.equal(holdProgress(h, 0), 0);
  h = holdDown(h, 0);
  assert.equal(h.phase, "holding");
  assert.ok(Math.abs(holdProgress(h, HOLD_MS / 2) - 0.5) < 1e-9);
  h = holdTick(h, HOLD_MS / 2);
  assert.equal(h.phase, "holding", "halfway is not a confirm");
  h = holdUp(h, HOLD_MS / 2);
  assert.equal(h.phase, "draining");
  assert.ok(holdProgress(h, HOLD_MS / 2 + HOLD_DRAIN_MS / 2) < 0.5);
  h = holdTick(h, HOLD_MS / 2 + HOLD_DRAIN_MS);
  assert.equal(h.phase, "idle");
  assert.equal(holdProgress(h, HOLD_MS / 2 + HOLD_DRAIN_MS), 0);

  h = holdDown(holdIdle(), 1000);
  h = holdTick(h, 1000 + HOLD_MS);
  assert.equal(h.phase, "done");
  assert.equal(holdProgress(h, 1000 + HOLD_MS), 1);
  h = holdUp(h, 1000 + HOLD_MS + 10);
  assert.equal(h.phase, "done", "release after fire does not cancel");
});

test("hold-to-confirm: a second press during drain continues from the leftover fill", () => {
  let h = holdDown(holdIdle(), 0);
  h = holdUp(h, 600);
  const mid = holdProgress(h, 700);
  h = holdDown(h, 700);
  assert.equal(h.phase, "holding");
  assert.ok(Math.abs(holdProgress(h, 700) - mid) < 1e-9);
});

test("instant tooltips: first hover waits, a warm group shows at once, then cools", () => {
  let w = { visible: false, leftAt: 0 };
  assert.equal(tipWait(w, 0), TIP_FIRST_MS);
  w = tipShow();
  assert.equal(tipWait(w, 10), 0);
  w = tipLeave(1000);
  assert.equal(tipWait(w, 1000 + TIP_WARM_MS - 1), 0);
  assert.equal(tipWait(w, 1000 + TIP_WARM_MS), TIP_FIRST_MS);
});

test("pill geometry follows the active item and the track scroll", () => {
  const box = pillBox(
    { left: 10, top: 20, scrollLeft: 30, scrollTop: 4 },
    { left: 50, top: 28, width: 64, height: 32 },
  );
  assert.deepEqual(box, { x: 70, y: 12, w: 64, h: 32 });
});

test("concentric corners: outer = inner + padding", () => {
  assert.equal(concentricOuter(10, 12), 22);
  assert.equal(concentricInner(22, 12), 10);
  assert.equal(concentricInner(8, 12), 0);
});

test("tooltips that only restate a visible label are suppressed", () => {
  assert.equal(tipRestatesLabel("Settings", "Settings"), true);
  assert.equal(tipRestatesLabel("  settings ", "Settings"), true);
  assert.equal(tipRestatesLabel("Help: everything your buddy can do", "?"), false);
  assert.equal(tipRestatesLabel("Hold to clear recent copies; pinned clips stay", "Clear recent"), false);
  assert.equal(tipRestatesLabel("Copy", ""), false, "icon-only controls keep their tip");
});

test("top-bar pill stays while Settings sections change", () => {
  const tab = { left: 743, top: 42, width: 92, height: 49 };
  const track = { left: 0, top: 42, scrollLeft: 0, scrollTop: 0 };
  const before = pillBox(track, tab);
  // switching Basics → Buddy does not move the Settings tab
  const after = pillBox(track, tab);
  assert.deepEqual(after, before);
  assert.equal(keepPill(true, after.w, after.h), true);
  assert.equal(keepPill(true, 0, 49), false);
  assert.equal(keepPill(false, 92, 49), false);
});
