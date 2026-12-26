import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULTS, migrate, type Settings } from "../src/shared/settings.ts";
import {
  DIAL_ARC_R, DIAL_CX, DIAL_CY, FOCUS_DIAL_THEME_DEFAULT, FOCUS_FACE_DEFAULT,
  arcCircumference, arcDashoffset, arcLead, arcStrokeTip, dotsLit, normalizeFocusDialTheme, normalizeFocusFace,
  remainingFrac, waveLevel,
} from "../src/shared/focusdial.ts";

test("focus face and dial theme default to dots on a dark surface", () => {
  assert.equal(DEFAULTS.focusFace, "dots");
  assert.equal(DEFAULTS.focusDialTheme, "dark");
  assert.equal(FOCUS_FACE_DEFAULT, "dots");
  assert.equal(FOCUS_DIAL_THEME_DEFAULT, "dark");
});

test("saved focus face and dial theme persist; unknown values fall back", () => {
  const kept = migrate({ ...DEFAULTS, focusFace: "wave", focusDialTheme: "ink" } as Settings, { focusFace: "wave", focusDialTheme: "ink" });
  assert.equal(kept.focusFace, "wave");
  assert.equal(kept.focusDialTheme, "ink");
  const blank = migrate({ ...DEFAULTS, focusFace: undefined as any, focusDialTheme: undefined as any } as Settings, {});
  assert.equal(blank.focusFace, "dots");
  assert.equal(blank.focusDialTheme, "dark");
  const bad = migrate({ ...DEFAULTS, focusFace: "neon" as any, focusDialTheme: "glass" as any } as Settings, { focusFace: "neon", focusDialTheme: "glass" });
  assert.equal(bad.focusFace, "dots");
  assert.equal(bad.focusDialTheme, "dark");
  assert.equal(normalizeFocusFace("breathe"), "breathe");
  assert.equal(normalizeFocusFace("ARC"), "dots");
  assert.equal(normalizeFocusDialTheme("ink"), "ink");
  assert.equal(normalizeFocusDialTheme("paper"), "dark");
});

test("dotsLit counts remaining perimeter dots and clamps bad fractions", () => {
  assert.equal(dotsLit(1), 60);
  assert.equal(dotsLit(0), 0);
  assert.equal(dotsLit(0.5), 30);
  assert.equal(dotsLit(0.51), 31);
  assert.equal(dotsLit(1.4), 60);
  assert.equal(dotsLit(-0.2), 0);
  assert.equal(dotsLit(Number.NaN), 0);
});

test("arc dashoffset and leading-dot coordinates follow remaining time", () => {
  const c = arcCircumference(DIAL_ARC_R);
  assert.equal(arcDashoffset(1, c), 0);
  assert.equal(arcDashoffset(0, c), c);
  assert.ok(Math.abs(arcDashoffset(0.25, c) - c * 0.75) < 1e-9);
  const start = arcLead(DIAL_CX, DIAL_CY, DIAL_ARC_R, 1);
  assert.ok(Math.abs(start.x - DIAL_CX) < 1e-9);
  assert.ok(Math.abs(start.y - (DIAL_CY - DIAL_ARC_R)) < 1e-9);
  const quarter = arcLead(DIAL_CX, DIAL_CY, DIAL_ARC_R, 0.75);
  assert.ok(Math.abs(quarter.x - (DIAL_CX - DIAL_ARC_R)) < 1e-9, "remaining 0.75 puts the tip at 9 o'clock");
  assert.ok(Math.abs(quarter.y - DIAL_CY) < 1e-9);
  const half = arcLead(DIAL_CX, DIAL_CY, DIAL_ARC_R, 0.5);
  assert.ok(Math.abs(half.x - DIAL_CX) < 1e-9);
  assert.ok(Math.abs(half.y - (DIAL_CY + DIAL_ARC_R)) < 1e-9);
  for (const rem of [0, 0.25, 0.5, 0.74, 0.75, 1]) {
    const lead = arcLead(DIAL_CX, DIAL_CY, DIAL_ARC_R, rem);
    const tip = arcStrokeTip(DIAL_CX, DIAL_CY, DIAL_ARC_R, rem, c);
    assert.ok(Math.abs(lead.x - tip.x) < 1e-9, `lead x matches arc tip at ${rem}`);
    assert.ok(Math.abs(lead.y - tip.y) < 1e-9, `lead y matches arc tip at ${rem}`);
  }
});

test("wave level clamps to 0..1 and remainingFrac is safe on bad totals", () => {
  assert.equal(waveLevel(0.58), 0.58);
  assert.equal(waveLevel(1.8), 1);
  assert.equal(waveLevel(-3), 0);
  assert.equal(waveLevel(Number.NaN), 0);
  assert.equal(remainingFrac(30_000, 60_000), 0.5);
  assert.equal(remainingFrac(90_000, 60_000), 1);
  assert.equal(remainingFrac(10_000, 0), 0);
  assert.equal(remainingFrac(Number.NaN, 60_000), 0);
  assert.equal(remainingFrac(0, 60_000, true), 1);
});
