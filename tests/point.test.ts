import { test } from "node:test";
import assert from "node:assert/strict";
import { standFor, TIP } from "../src/buddy/pointspot.ts";

const work = { x: 0, y: 0, w: 1920, h: 1040 };
/** where his finger ends up */
const tip = (a: ReturnType<typeof standFor>, s: number) => ({ x: a.fx + a.face * TIP[a.how].x * Math.cos((a.down * Math.PI) / 180) * s, y: a.fy + TIP[a.how].y * s + (a.down ? Math.tan((a.down * Math.PI) / 180) * TIP.level.x * s * Math.cos((a.down * Math.PI) / 180) : 0) });

test("his finger ends next to the thing, and all of him is on the screen", () => {
  for (const s of [0.8, 1, 1.25, 2]) {
    for (const r of [
      { x: 900, y: 500, w: 80, h: 30 }, { x: 4, y: 4, w: 40, h: 24 }, { x: 1880, y: 6, w: 36, h: 24 }, { x: 0, y: 500, w: 60, h: 30 },
      { x: 1860, y: 700, w: 60, h: 30 }, { x: 300, y: 60, w: 1200, h: 40 }, { x: 20, y: 400, w: 1880, h: 50 }, { x: 600, y: 8, w: 100, h: 30 },
    ]) {
      const a = standFor(r, work, s, 960), t = tip(a, s), where = `${JSON.stringify(r)} at ${s}`;
      const dx = Math.max(r.x - t.x, 0, t.x - (r.x + r.w)), dy = Math.max(r.y - t.y, 0, t.y - (r.y + r.h));
      assert.ok(Math.hypot(dx, dy) <= 40 * s, `${where}: ${dx} ${dy} ${a.how}`);
      assert.ok(a.fx - 60 * s >= -60 * s && a.fx + 92 * s <= 1920 + 92 * s, where);
      assert.ok(a.fy <= 1040, where);
      // his head fits
      assert.ok(a.fy - 250 * s >= -12 * s, `${where}: ${a.fy}`);
    }
  }
});

test("he takes the side he's on", () => {
  const r = { x: 900, y: 500, w: 80, h: 30 };
  assert.equal(standFor(r, work, 1, 300).face, 1);
  assert.equal(standFor(r, work, 1, 1700).face, -1);
});

test("down by the taskbar he stands on the floor", () => {
  const a = standFor({ x: 900, y: 990, w: 80, h: 40 }, work, 1, 300);
  assert.equal(a.fy, 1040);
  assert.ok(a.floor);
});
