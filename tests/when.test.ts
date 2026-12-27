import { test } from "node:test";
import assert from "node:assert/strict";
import { fmtAgo, fmtAgoWait, fmtDateTime, fmtHm, fmtMin12, fmtTime, fmtWhen } from "../src/shared/when.ts";

test("times are 12-hour with no leading zero on the hour", () => {
  assert.equal(fmtClockSafe(9, 5), "9:05 AM");
  assert.equal(fmtHm("09:05"), "9:05 AM");
  assert.equal(fmtHm("15:30"), "3:30 PM");
  assert.equal(fmtHm("00:00"), "12:00 AM");
  assert.equal(fmtHm("12:00"), "12:00 PM");
  assert.equal(fmtMin12(9 * 60 + 5), "9:05 AM");
  const d = new Date(2026, 11, 27, 9, 5);
  assert.equal(fmtTime(d), "9:05 AM");
  assert.equal(fmtDateTime(d), "Dec 27, 9:05 AM");
});

test("relative ages use the short m/h form", () => {
  assert.equal(fmtAgo(10_000), "just now");
  assert.equal(fmtAgo(5 * 60_000), "5m ago");
  assert.equal(fmtAgo(2 * 3600_000), "2h ago");
  assert.equal(fmtAgoWait(6 * 60_000 + 1000), "6m ago");
  assert.equal(fmtAgoWait(9_000), "9s ago");
});

test("older phone history uses month-first date and time", () => {
  const now = new Date(2026, 11, 27, 18, 0).getTime();
  const old = new Date(2026, 11, 26, 21, 5).getTime();
  assert.equal(fmtWhen(old, now), "Dec 26, 9:05 PM");
  assert.equal(fmtWhen(now - 5 * 60_000, now), "5m ago");
});

function fmtClockSafe(h: number, m: number) {
  return fmtHm(`${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}`);
}
