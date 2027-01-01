import { test } from "node:test";
import assert from "node:assert/strict";
import { characterStateForAction, characterStateForVoice } from "../src/shared/character-state.ts";
import { parseCharacter, parseManifest, resolvedAssetState } from "../src/shared/characters.ts";
import { alphaBounds, characterBounds, characterContains, characterHitRects, fittedCharacterRect, localCharacterRect, normalizeCharacterGeometry, physicalCharacterRect, transformCharacterPoint } from "../src/shared/character-geometry.ts";
import { sanitizeSvg } from "../src/shared/skins.ts";
import { FRAME_FPS, frameTier } from "../src/buddy/frame-budget.ts";

const IDLE = { kind: "svg", mime: "image/svg+xml", src: '<svg><circle r="8"/></svg>' };

test("closed-eye awake actions never select resting artwork", (): void => {
  for (const action of ["drink", "stretch", "blink", "wakeUp", "sleepyBlink"]) assert.notEqual(characterStateForAction({ action }), "resting", action);
  assert.equal(characterStateForAction({ action: "sleep" }), "resting");
  assert.equal(characterStateForAction({ action: "nap" }), "resting");
  assert.equal(characterStateForAction({ action: "type", happy: true }), "working");
  assert.equal(characterStateForAction({ action: "holdSign" }), "attention");
  assert.equal(characterStateForAction({ action: "claudeAsks" }), "permission");
});

test("voice phases communicate distinct behavioral meanings", (): void => {
  assert.deepEqual(["listen", "think", "do", "done", "huh", "bye"].map(characterStateForVoice), ["listening", "thinking", "working", "success", "failure", "neutral"]);
});

test("optional expressive artwork falls back through the legacy six states", (): void => {
  const pack = parseCharacter({ id: "test-pack", states: { idle: IDLE, working: IDLE, alert: IDLE, happy: IDLE } })!;
  assert.equal(resolvedAssetState(pack, "thinking"), "working");
  assert.equal(resolvedAssetState(pack, "permission"), "alert");
  assert.equal(resolvedAssetState(pack, "success"), "happy");
  assert.equal(resolvedAssetState(pack, "unknown"), "idle");
  pack.states.thinking = IDLE;
  assert.equal(resolvedAssetState(pack, "thinking"), "thinking");
});

test("manifest and loaded geometry normalize identically", (): void => {
  const geometry = { width: 900, height: 10, anchor: { x: -1, y: 0.8 }, hitArea: { x: 0.2, y: 0.1, w: 2, h: 0.8 } };
  const manifest = parseManifest({ id: "geometry-test", geometry, states: { idle: "idle.svg" } })!;
  const loaded = parseCharacter({ id: "geometry-test", geometry, states: { idle: IDLE } })!;
  assert.deepEqual(manifest.geometry, loaded.geometry);
  assert.deepEqual(manifest.geometry, { width: 400, height: 40, anchor: { x: 0, y: 0.8 }, hitArea: { x: 0.2, y: 0.1, w: 0.8, h: 0.8 } });
});

test("object fit and anchor share the drawing coordinate system", (): void => {
  const geometry = normalizeCharacterGeometry(undefined);
  const fitted = fittedCharacterRect(geometry, { width: 200, height: 100 });
  assert.deepEqual(fitted, { x: 0, y: 150, w: 200, h: 100 });
  assert.deepEqual(localCharacterRect({ geometry, fitted, ink: { x: 0, y: 0, w: 1, h: 1 } }), { x: -100, y: -100, w: 200, h: 100 });
});

test("transparent margins and empty artwork do not block the pointer", (): void => {
  const data = new Uint8ClampedArray(8 * 8 * 4);
  assert.deepEqual(alphaBounds({ width: 8, height: 8, data }), { x: 0, y: 0, w: 0, h: 0 });
  for (let row = 2; row <= 6; row++) for (let column = 2; column <= 5; column++) data[(row * 8 + column) * 4 + 3] = 255;
  assert.deepEqual(alphaBounds({ width: 8, height: 8, data }), { x: 0.25, y: 0.25, w: 0.5, h: 0.625 });
});

test("inverse pointer checks match scale, flip, squash and rotation", (): void => {
  const rect = { x: -80, y: -200, w: 160, h: 200 };
  for (const scale of [0.4, 1, 1.8, 2.2]) for (const flip of [-1, 1]) for (const rotation of [-35, 0, 27, 90]) {
    const transform = { x: 140, y: 340, scaleX: scale * flip * 1.2, scaleY: scale * 0.8, rotation };
    assert.equal(characterContains({ rect, transform, point: transformCharacterPoint({ x: 0, y: -100 }, transform) }), true);
    assert.equal(characterContains({ rect, transform, point: transformCharacterPoint({ x: 100, y: -100 }, transform) }), false);
  }
  assert.equal(characterBounds(rect, { x: 140, y: 340, scaleX: 1.8, scaleY: 1.8, rotation: 0 }).w, 288);
});

test("native hit rectangles exclude large empty corners of rotated art", (): void => {
  const rect = { x: -10, y: -100, w: 20, h: 100 }, transform = { x: 140, y: 340, scaleX: -1.8, scaleY: 1.8, rotation: 45 };
  const bounds = characterBounds(rect, transform), strips = characterHitRects(rect, transform);
  assert.equal(strips.length, 16);
  assert.ok(strips.reduce((total: number, strip: { w: number; h: number }): number => total + strip.w * strip.h, 0) < bounds.w * bounds.h * 0.75);
  assert.equal(characterContains({ rect, transform, point: { x: bounds.x + 1, y: bounds.y + 1 } }), false);
});

test("quiet sleep keeps its 10 fps budget while urgent effects retain responsiveness", (): void => {
  const quiet = { action: "low" as const, urgent: false, blending: false, fastEffects: false };
  assert.equal(FRAME_FPS[frameTier(quiet)], 10);
  assert.equal(frameTier({ ...quiet, blending: true }), "mid");
  assert.equal(frameTier({ ...quiet, fastEffects: true }), "mid");
  assert.equal(frameTier({ ...quiet, urgent: true }), "high");
});

test("standalone SVG retains case-sensitive bounds, gradients and clip paths", (): void => {
  const source = '<svg viewBox="0 0 200 100" preserveAspectRatio="xMidYMax meet"><defs><linearGradient id="paint" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#fff"/></linearGradient><clipPath id="crop"><rect width="10" height="10"/></clipPath></defs><rect width="200" height="100" fill="url(#paint)"/></svg>';
  const clean = sanitizeSvg(source);
  for (const token of ["viewBox=", "preserveAspectRatio=", "gradientUnits=", "<linearGradient", "</linearGradient>", "<clipPath"]) assert.ok(clean.includes(token), token);
  assert.equal(sanitizeSvg(clean), clean);
});

test("fractional DPI rounds adjacent native pointer strips outward without gaps", (): void => {
  for (const scale of [1, 1.25, 1.5, 1.75, 2]) {
    const origin = { x: -1920.3, y: 100.2 };
    const first = physicalCharacterRect({ rect: { x: 12.3, y: 15.2, w: 32.1, h: 7.3 }, origin, scale });
    const second = physicalCharacterRect({ rect: { x: 12.3, y: 22.5, w: 32.1, h: 7.3 }, origin, scale });
    assert.ok(first.y + first.h >= second.y);
    assert.ok(first.x <= origin.x + 12.3 * scale);
    assert.ok(first.x + first.w >= origin.x + 44.4 * scale);
  }
  assert.deepEqual(physicalCharacterRect({ rect: { x: 0, y: 0, w: 0, h: 0 }, origin: { x: -1920, y: 0 }, scale: 1.5 }), { x: 0, y: 0, w: 0, h: 0 });
});
