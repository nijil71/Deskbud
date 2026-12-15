// node --experimental-strip-types --no-warnings --test local/aiplan.test.ts
// (local: not in npm test until the AI code is public)
import { test } from "node:test";
import assert from "node:assert/strict";
import { aiFrom, applyAi, aiSummary, costLine, downloadFor, memoryFor, type DlState, type AiId } from "../src/ai/aiplan.ts";
import type { AiCfg } from "../src/ai/aicfg.ts";

const off: AiCfg = {
  on: false, writing: false, fix_in_place: false, autofix: false, tidy: false, find: false, phone: false, better_writing: false, prewarm: false,
  models: { writing: { kind: "default" }, brain: { kind: "default" }, embed: { kind: "default" } }, keys: { writing: false, brain: false, embed: false },
};

const pack = (id: string, size: number, state = "missing", done = 0) => ({ id, title: id, source: "", license: "", size, done, state, needed: false, error: null });
const dl = (ready: string[] = []): DlState => ({
  busy: false, paused: false, done: 0, total: 0, too_small: [], ram_mb: 16000,
  packs: [pack("engine", 26e6), pack("small", 1.28e9), pack("big", 2.48e9), pack("eyes", 0.67e9), pack("search", 0.64e9), pack("voice", 0.5e9)].map((p) => (ready.includes(p.id) ? { ...p, state: "ready", done: p.size } : p)),
  needs: {
    writing: { packs: ["engine", "small"], too_small: false }, fix_in_place: { packs: ["engine", "small"], too_small: false },
    autofix: { packs: [], too_small: false }, better_writing: { packs: ["engine", "big"], too_small: false },
    tidy: { packs: ["engine", "big", "eyes"], too_small: false }, find: { packs: ["engine", "big", "eyes", "search"], too_small: false },
    phone: { packs: ["engine", "big", "eyes", "voice"], too_small: false },
  },
});

test("writing alone downloads the engine and the small model", () => {
  const d = downloadFor(["writing", "fix_in_place"], dl());
  assert.equal(d.bytes, 26e6 + 1.28e9);
  assert.equal(memoryFor(d.packs), 2);
  assert.equal(costLine(["writing"], dl()), "1.3 GB download · about 2 GB of memory while it works");
});

test("what's already here isn't counted, and auto-fix downloads nothing", () => {
  assert.equal(downloadFor(["writing"], dl(["engine", "small"])).bytes, 0);
  assert.equal(costLine(["writing"], dl(["engine", "small"])), "Already downloaded · about 2 GB of memory while it works");
  assert.equal(costLine(["autofix"], dl()), "No download");
  assert.equal(costLine([], dl()), "");
  // a half-downloaded pack counts only what's left
  const d = dl();
  d.packs[1] = pack("small", 1.28e9, "waiting", 0.28e9);
  assert.equal(downloadFor(["writing"], d).bytes, 26e6 + 1e9);
});

test("the 4B features share their download", () => {
  const d = downloadFor(["tidy", "find", "phone"], dl(["engine"]));
  assert.equal(d.bytes, 2.48e9 + 0.67e9 + 0.64e9 + 0.5e9);
  assert.equal(memoryFor(d.packs), 4);
});

test("under 8 GB the 4B features are named, not downloaded", () => {
  const d = dl();
  d.needs.tidy = { packs: [], too_small: true };
  const r = downloadFor(["writing", "tidy"], d);
  assert.deepEqual(r.tooSmall, ["tidy"]);
  assert.equal(r.bytes, 26e6 + 1.28e9);
});

test("the welcome cards start from the settings, and Not now changes nothing", () => {
  assert.deepEqual([...aiFrom(off)], []);
  assert.deepEqual([...aiFrom({ ...off, writing: true })], []); // AI off: nothing's picked
  assert.deepEqual([...aiFrom({ ...off, on: true, fix_in_place: true, find: true })].sort(), ["find", "writing"]);
  assert.deepEqual(applyAi(new Set(), new Set()), {});
  const now = new Set<AiId>(["writing", "find"]);
  assert.deepEqual(applyAi(new Set(now), now), {});
});

test("picking a card switches its features and AI on; unpicking switches only its own off", () => {
  assert.deepEqual(applyAi(new Set<AiId>(["writing"]), new Set()), { writing: true, fix_in_place: true, on: true });
  assert.deepEqual(applyAi(new Set<AiId>(["writing"]), new Set<AiId>(["writing", "tidy"])), { tidy: false });
});

test("the summary line", () => {
  assert.equal(aiSummary(new Set(), dl()), "");
  assert.equal(aiSummary(new Set<AiId>(["writing"]), dl()), "Writing help, with its model downloading in the background (1.3 GB)");
  assert.equal(aiSummary(new Set<AiId>(["writing", "autofix"]), dl(["engine", "small"])), "Writing help and Fix typos as I type, on this PC");
});
