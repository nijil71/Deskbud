import { test } from "node:test";
import assert from "node:assert/strict";
import {
  parseCharacter, parseManifest, safeCharPath, stateAsset, stateForAction,
  resolveCharacterId, setCustomCharacters, findCharacter, BUILTIN_CHARACTER, allCharacters,
} from "../src/shared/characters.ts";
import { sanitizeSvg } from "../src/shared/skins.ts";
import { migrate, DEFAULTS, type Settings } from "../src/shared/settings.ts";
import { classifyImportPath, safeZipEntry } from "../src/shared/importpack.ts";
import { BUILTIN_CAST, BUILTIN_CAST_IDS } from "../src/shared/builtin-chars.ts";
import { CAST, CAST_IDS, findCast, isCastId } from "../src/buddy/cast.ts";

const idle = { kind: "svg", mime: "image/svg+xml", src: `<svg><circle cx="8" cy="8" r="6" fill="#f4c38a"/></svg>` };

test("parse a loaded character pack", () => {
  const pack = parseCharacter({
    id: "Pip",
    name: "Pip",
    author: "Ada",
    version: "1.0.0",
    scale: 1.1,
    flipOnLeft: true,
    pixelated: false,
    states: { idle, walk: { kind: "svg", mime: "image/svg+xml", src: `<svg><rect width="4" height="4" fill="#000"/></svg>` } },
  });
  assert.ok(pack);
  assert.equal(pack!.id, "pip");
  assert.equal(pack!.scale, 1.1);
  assert.ok(pack!.states.walk);
});

test("missing states fall back to idle", () => {
  const pack = parseCharacter({ id: "solo", name: "Solo", states: { idle } })!;
  assert.equal(stateAsset(pack, "walk").src, pack.states.idle!.src);
  assert.equal(stateAsset(pack, "sleep").src, pack.states.idle!.src);
  assert.equal(stateAsset(pack, "nope").src, pack.states.idle!.src);
});

test("manifest validation requires idle and safe file names", () => {
  assert.equal(parseManifest({ id: "pip", name: "Pip", states: { walk: "walk.svg" } }), null);
  const man = parseManifest({ id: "pip", name: "Pip", states: { idle: "idle.svg", walk: "walk.png" } });
  assert.equal(man?.files.idle, "idle.svg");
  assert.equal(man?.files.walk, "walk.png");
  assert.equal(parseManifest({ id: "pip", states: { idle: "../idle.svg" } }), null);
});

test("path traversal, URLs and parent paths are rejected", () => {
  assert.equal(safeCharPath("../idle.svg"), null);
  assert.equal(safeCharPath("a/b.svg"), null);
  assert.equal(safeCharPath("..\\idle.png"), null);
  assert.equal(safeCharPath("https://evil.test/x.png"), null);
  assert.equal(safeCharPath("idle.exe"), null);
  assert.equal(safeCharPath("idle.svg"), "idle.svg");
  assert.equal(safeCharPath("walk.webp"), "walk.webp");
});

test("SVG state files are sanitised", () => {
  const pack = parseCharacter({
    id: "svgcat",
    name: "Svg",
    states: { idle: { kind: "svg", mime: "image/svg+xml", src: `<svg onclick="alert(1)"><script>alert(1)</script><circle cx="4" cy="4" r="3" fill="#000"/></svg>` } },
  })!;
  assert.equal(/script|onclick/i.test(pack.states.idle!.src), false);
  assert.match(pack.states.idle!.src, /<circle/);
  const dirty = sanitizeSvg(`<image href="https://evil.test/x.png"/><circle r="1" fill="#000"/>`);
  assert.equal(dirty.includes("<image"), false);
});

test("deleted or invalid packs fall back to the built-in buddy", () => {
  setCustomCharacters([]);
  assert.equal(resolveCharacterId("gone"), BUILTIN_CHARACTER);
  const pack = parseCharacter({ id: "pip", name: "Pip", states: { idle } })!;
  setCustomCharacters([pack]);
  assert.equal(resolveCharacterId("pip"), "pip");
  assert.equal(findCharacter("pip")?.name, "Pip");
  setCustomCharacters([]);
  assert.equal(resolveCharacterId("pip"), BUILTIN_CHARACTER);
});

test("settings migrate keeps a character id", () => {
  const blank = migrate({ ...DEFAULTS, character: "" } as Settings, {});
  assert.equal(blank.character, "builtin");
  const custom = migrate({ ...DEFAULTS, character: "Pip" } as Settings, { character: "Pip" });
  assert.equal(custom.character, "pip");
});

test("import paths classify folder, zip and skin json", () => {
  assert.equal(classifyImportPath("C:\\packs\\pip"), "folder");
  assert.equal(classifyImportPath("/tmp/pip.zip"), "zip");
  assert.equal(classifyImportPath("sunset.json"), "skin");
  assert.equal(classifyImportPath("notes.txt"), "unknown");
});

test("zip entry names reject zip-slip and absolute paths", () => {
  assert.equal(safeZipEntry("idle.svg"), true);
  assert.equal(safeZipEntry("pip/idle.svg"), true);
  assert.equal(safeZipEntry("../idle.svg"), false);
  assert.equal(safeZipEntry("pip/../../idle.svg"), false);
  assert.equal(safeZipEntry("/tmp/idle.svg"), false);
  assert.equal(safeZipEntry("C:/idle.svg"), false);
});

test("built-in catalog has Default plus the six ink characters", () => {
  assert.deepEqual(BUILTIN_CAST_IDS, ["ronin", "kaito", "sora", "nyx", "vesper", "sumi"]);
  for (const c of BUILTIN_CAST) {
    assert.ok(c.states.idle?.src.includes("<svg"));
    for (const state of ["idle", "walk", "working", "happy", "sleep", "alert"] as const) {
      assert.ok(c.states[state]?.src.includes("<svg"), `${c.id} ${state}`);
    }
    assert.equal(stateAsset(c, "missing").src, c.states.idle!.src);
  }
});

test("built-in characters are live rig definitions, not stick-figure packs", () => {
  assert.deepEqual([...CAST_IDS], ["ronin", "kaito", "sora", "nyx", "vesper", "sumi"]);
  assert.equal(isCastId("ronin"), true);
  assert.equal(isCastId("pip"), false);
  assert.equal(findCast("sora")?.name, "Sora");
  for (const id of CAST_IDS) {
    const c = CAST[id];
    assert.ok(c.head.length >= 12, `${id} head`);
    assert.ok(c.hair.hair.length >= 20, `${id} hair mass`);
    assert.ok(c.hair.tufts.length === 3, `${id} hair springs`);
    assert.ok(c.strands.length >= 3, `${id} hair strands`);
    assert.ok(c.outfit.length >= 6, `${id} outfit`);
    assert.ok(c.outfit.filter((p) => p[2]).length >= 2, `${id} tailored hem`);
    assert.ok(c.outfitSvg.includes("<path"), `${id} clothes`);
    assert.ok(c.shoeSvg.includes("<path"), `${id} shoes`);
    assert.ok(c.thumb.includes("<svg"), `${id} thumb`);
    assert.ok(c.thumb.includes("viewBox"), `${id} thumb viewBox`);
    assert.ok(c.thumb.includes("stroke-linejoin=\"round\""), `${id} thumb sloped sleeves`);
    assert.ok(c.colors.iris.startsWith("#"), `${id} iris`);
    assert.ok(c.restFace.includes("<path"), `${id} rest face`);
  }
  assert.ok(CAST.ronin.neckSvg.includes("9b2f36"), "Ronin scarf");
  assert.ok(CAST.sora.hatSvg.includes("rotate"), "Sora bucket hat");
  assert.ok(CAST.sora.neckSvg.includes("ellipse"), "Sora headphones");
  assert.equal(CAST.nyx.eyewear, "visor");
  assert.equal(CAST.vesper.eyewear, "specs");
  assert.ok(CAST.vesper.hatSvg.includes("rotate"), "Vesper witch hat");
  assert.equal(CAST.kaito.thumb.includes("L80 18"), false, "Kaito thumb fringe is not the old triangle crown");
  assert.ok(/[CQ]/.test(CAST.kaito.bangs), "Kaito fringe uses curved locks");
  assert.equal(CAST.kaito.bangs.includes("^^^^"), false, "Kaito fringe is not a sawtooth");
});

test("character picker lists Default, built-ins, then imported packs", () => {
  setCustomCharacters([]);
  assert.deepEqual(allCharacters().map((c) => c.id), ["builtin", "ronin", "kaito", "sora", "nyx", "vesper", "sumi"]);
  const pack = parseCharacter({ id: "pip", name: "Pip", states: { idle } })!;
  setCustomCharacters([pack]);
  assert.deepEqual(allCharacters().map((c) => c.id), ["builtin", "ronin", "kaito", "sora", "nyx", "vesper", "sumi", "pip"]);
  assert.equal(resolveCharacterId("kaito"), "kaito");
  assert.equal(findCharacter("sumi")?.name, "Sumi");
  assert.equal(resolveCharacterId("pip"), "pip");
  assert.equal(resolveCharacterId("builtin"), "builtin");
  setCustomCharacters([]);
  assert.equal(resolveCharacterId("pip"), "builtin");
  assert.equal(resolveCharacterId("nyx"), "nyx");
});

test("action names map onto pack states", () => {
  assert.equal(stateForAction("walk"), "walk");
  assert.equal(stateForAction("nap"), "sleep");
  assert.equal(stateForAction("type"), "working");
  assert.equal(stateForAction("pet"), "happy");
  assert.equal(stateForAction("ask"), "alert");
  assert.equal(stateForAction("idle"), "idle");
});
