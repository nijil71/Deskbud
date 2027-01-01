import { test } from "node:test";
import assert from "node:assert/strict";
import { editRegion, initialRegion } from "../src/studio/geometry.ts";

const BOUNDS = { x: 0, y: 0, w: 640, h: 480 };
const REGION = { x: 20, y: 30, w: 200, h: 100 };

test("numeric crop editing clamps position and size to the picture", (): void => {
  assert.deepEqual(editRegion({ region: REGION, bounds: BOUNDS, field: "x", value: -20 }), { ...REGION, x: 0 });
  assert.deepEqual(editRegion({ region: REGION, bounds: BOUNDS, field: "w", value: 1000 }), { ...REGION, w: 620 });
  assert.deepEqual(editRegion({ region: REGION, bounds: BOUNDS, field: "h", value: 0 }), { ...REGION, h: 8 });
  const edge = editRegion({ region: REGION, bounds: BOUNDS, field: "x", value: 1000 });
  assert.equal(edge.x + edge.w, BOUNDS.w);
  assert.equal(edge.w, 8);
});

test("empty or nonfinite geometry cannot destroy an existing crop", (): void => {
  assert.equal(editRegion({ region: REGION, bounds: BOUNDS, field: "w", value: Number.NaN }), REGION);
  assert.equal(editRegion({ region: REGION, bounds: BOUNDS, field: "x", value: Number.POSITIVE_INFINITY }), REGION);
});

test("small images and fractional inputs remain valid", (): void => {
  const bounds = { x: 0, y: 0, w: 3, h: 4 };
  assert.deepEqual(editRegion({ region: bounds, bounds, field: "w", value: -1 }), bounds);
  assert.equal(editRegion({ region: REGION, bounds: BOUNDS, field: "x", value: 25.6 }).x, 26);
  const initial = initialRegion(BOUNDS);
  assert.ok(initial.w > 0 && initial.h > 0 && initial.x + initial.w <= BOUNDS.w && initial.y + initial.h <= BOUNDS.h);
});
