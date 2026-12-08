import { test } from "node:test";
import assert from "node:assert/strict";
import { describe, rel, hexOf, hslOf } from "../src/services/insight.ts";

const now = Date.UTC(2026, 11, 8, 9, 0);
const when = (ms: number) => new Date(ms).toISOString().slice(0, 16).replace("T", " ") + " (local)";

test("insight: relative times", () => {
  assert.equal(rel(now + 23 * 60_000, now), "in 23 min");
  assert.equal(rel(now - 2 * 3600_000, now), "2 h ago");
  assert.equal(rel(now - 90 * 60_000, now), "1.5 h ago");
  assert.equal(rel(now - 3 * 86_400_000, now), "3 days ago");
  assert.equal(rel(now + 10_000, now), "just now");
});

test("insight: JWT says when it expires, and warns about unsigned ones", () => {
  const s = now / 1000;
  const live = describe({ kind: "jwt", alg: "RS256", iat: s - 3600, exp: s + 23 * 60, nbf: null }, now, when)!;
  assert.equal(live.title, "Token expires in 23 min");
  assert.equal(live.note, "RS256 · issued 1 h ago");
  const dead = describe({ kind: "jwt", alg: "HS256", iat: null, exp: s - 7200, nbf: null }, now, when)!;
  assert.equal(dead.title, "Token expired 2 h ago");
  assert.equal(dead.icon, "alert");
  const forever = describe({ kind: "jwt", alg: "none", iat: null, exp: null, nbf: null }, now, when)!;
  assert.equal(forever.title, "This token never expires");
  assert.match(forever.note, /unsigned/);
  assert.equal(live.acts.length, 0, "nothing of the token is ever copied back out");
});

test("insight: timestamps become local time, with the other notation one click away", () => {
  const v = describe({ kind: "time", ms: now - 2 * 3600_000, from: "seconds" }, now, when)!;
  assert.equal(v.title, "2026-12-08 07:00 (local)");
  assert.equal(v.note, "2 h ago · from Unix seconds");
  assert.deepEqual(v.acts.map((a) => a.label), ["Copy local", "Copy ISO"]);
  assert.deepEqual(v.acts[1], { label: "Copy ISO", copy: "2026-12-08T07:00:00.000Z" });
  const iso = describe({ kind: "time", ms: now, from: "iso" }, now, when)!;
  assert.deepEqual(iso.acts[1], { label: "Copy Unix", copy: String(now / 1000) });
});

test("insight: colours", () => {
  assert.equal(hexOf(255, 136, 0), "#FF8800");
  assert.equal(hexOf(255, 136, 0, 0.5), "#FF880080");
  assert.equal(hslOf(255, 136, 0), "hsl(32 100% 50%)");
  assert.equal(hslOf(128, 128, 128), "hsl(0 0% 50%)");
  const v = describe({ kind: "color", r: 255, g: 136, b: 0, a: 1, from: "hex" }, now, when)!;
  assert.equal(v.title, "rgb(255 136 0)");
  assert.equal(v.swatch, "rgba(255,136,0,1)");
  assert.deepEqual(v.acts.map((a) => a.label), ["Copy RGB", "Copy HSL"]);
  const fromRgb = describe({ kind: "color", r: 10, g: 20, b: 30, a: 0.5, from: "rgb" }, now, when)!;
  assert.equal(fromRgb.title, "#0A141E80");
});

test("insight: JSON offers the opposite of what it is", () => {
  const min = describe({ kind: "json", pretty: false, array: false, items: 12, bytes: 3500 }, now, when)!;
  assert.equal(min.title, "Minified JSON");
  assert.equal(min.note, "object with 12 keys · 3.4 KB");
  assert.deepEqual(min.acts, [{ label: "Prettify", op: "pretty" }]);
  const pretty = describe({ kind: "json", pretty: true, array: true, items: 40, bytes: 800 }, now, when)!;
  assert.deepEqual(pretty.acts, [{ label: "Minify", op: "minify" }]);
  assert.equal(pretty.note, "array of 40 · 800 bytes");
});

test("insight: URL-encoded text", () => {
  const v = describe({ kind: "urlEncoded", preview: "a b/c?d=e", escapes: 4 }, now, when)!;
  assert.equal(v.note, "a b/c?d=e");
  assert.deepEqual(v.acts, [{ label: "Copy decoded", op: "decode" }]);
});
