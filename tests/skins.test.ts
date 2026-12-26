import { test } from "node:test";
import assert from "node:assert/strict";
import {
  parseSkin, parseSkinJson, resolveSkin, resolveSkinId, setCustomSkins, sanitizeSvg,
  readPalette, BUILTIN, DEFAULT_SKIN, STARTER_TEMPLATE, starterTemplateJson,
} from "../src/shared/skins.ts";
import { migrate, DEFAULTS, type Settings } from "../src/shared/settings.ts";

test("built-in skins include Default, Night, Color, Neon and Paper", () => {
  assert.deepEqual(BUILTIN.map((s) => s.id), ["ink", "night", "color", "neon", "paper"]);
  assert.equal(BUILTIN[0].name, "Default");
  assert.equal(resolveSkin("ink").palette.ink, "#161313");
  assert.equal(resolveSkin("night").palette.paper, "#24232a");
});

test("parse a full skin.json pack", () => {
  const pack = parseSkin({
    id: "Sunset",
    name: "Sunset",
    author: "Ada",
    version: "1.2.0",
    palette: { ink: "#30180c", paper: "#fff4e0", accent: "#e07030" },
    layers: { overlay: `<circle cx="40" cy="-30" r="3" fill="#e07030"/>` },
  });
  assert.ok(pack);
  assert.equal(pack!.id, "sunset");
  assert.equal(pack!.author, "Ada");
  assert.equal(pack!.palette.ink, "#30180c");
  assert.equal(pack!.palette.hair, "#161313", "missing colours fall back to Default");
  assert.match(pack!.layers.overlay ?? "", /<circle/);
});

test("parse rejects junk, reserved ids and oversized JSON", () => {
  assert.equal(parseSkin(null), null);
  assert.equal(parseSkin({ id: "ink", name: "Nope" }), null);
  assert.equal(parseSkin({ id: "../etc", name: "Nope" }), null);
  assert.equal(parseSkinJson("{ not json"), null);
  assert.equal(parseSkinJson("x".repeat(70_000)), null);
  const fromFile = parseSkinJson(`{ "name": "From file", "palette": { "hair": "#abcdef" } }`, "from-file");
  assert.equal(fromFile?.id, "from-file");
  assert.equal(fromFile?.palette.hair, "#abcdef");
});

test("fill, stroke, eye, glasses and accessory overrides map onto the palette", () => {
  const p = readPalette({
    fill: { skin: "#f8dcc0", shirt: "#6fa8dc" },
    stroke: { color: "#1d1a1a" },
    eye: { fill: "#ffffff" },
    glasses: { stroke: "#1f3b73" },
    accessory: { color: "#f29e4c" },
  });
  assert.equal(p.skin, "#f8dcc0");
  assert.equal(p.shirt, "#6fa8dc");
  assert.equal(p.ink, "#1d1a1a");
  assert.equal(p.glass, "#1f3b73");
  assert.equal(p.accent, "#f29e4c");
});

test("missing or invalid selected skin falls back to Default", () => {
  setCustomSkins([]);
  assert.equal(resolveSkinId("gone"), DEFAULT_SKIN);
  assert.equal(resolveSkin("gone").id, "ink");
  const custom = parseSkin({ id: "mine", name: "Mine", palette: { ink: "#010101" } })!;
  setCustomSkins([custom]);
  assert.equal(resolveSkinId("mine"), "mine");
  setCustomSkins([]);
  assert.equal(resolveSkinId("mine"), "ink");
});

test("settings migrate keeps a custom skin id and repairs a blank one", () => {
  const blank = migrate({ ...DEFAULTS, skin: "" } as Settings, {});
  assert.equal(blank.skin, "ink");
  const custom = migrate({ ...DEFAULTS, skin: "My-Pack" } as Settings, { skin: "My-Pack" });
  assert.equal(custom.skin, "my-pack");
});

test("SVG sanitiser strips scripts, handlers, foreignObject and external URLs", () => {
  const dirty = `<g onclick="alert(1)"><script>alert(1)</script><foreignObject><body>x</body></foreignObject><image href="https://evil.test/x.png"/><use href="https://evil.test/x.svg#a"/><circle cx="1" cy="2" r="3" fill="#fff" onload="x"/><a href="javascript:alert(1)">x</a></g>`;
  const clean = sanitizeSvg(dirty);
  assert.equal(/script|onclick|onload|foreignObject|javascript:|https:\/\/|<image|<a/i.test(clean), false);
  assert.match(clean, /<circle/);
  assert.match(clean, /fill="#fff"/);
});

test("SVG sanitiser keeps fragment uses and palette variables", () => {
  const clean = sanitizeSvg(`<svg><defs><g id="m"><circle r="2"/></g></defs><use href="#m"/><path d="M0 0" stroke="var(--ink)"/></svg>`);
  assert.match(clean, /href="#m"/);
  assert.match(clean, /var\(--ink\)/);
});

test("SVG sanitiser rejects encoded javascript URLs", () => {
  const clean = sanitizeSvg(`<use href="java&#115;cript:alert(1)"/><circle r="1" fill="#000"/>`);
  assert.equal(/javascript/i.test(clean), false);
  assert.equal(clean.includes("<use"), false);
  assert.match(clean, /<circle/);
});

test("starter template is a valid pack", () => {
  const pack = parseSkinJson(starterTemplateJson());
  assert.equal(pack?.id, STARTER_TEMPLATE.id);
  assert.ok(pack?.layers.overlay);
});
