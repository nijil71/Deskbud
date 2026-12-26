import { test } from "node:test";
import assert from "node:assert/strict";
import {
  LOOK_DEFAULTS, normalizeLook, lookIsDefault, paletteWithLook, resetLookColors, lookAsSkin,
  HAIR_STYLES, GLASSES_STYLES, OUTFITS, EXTRAS,
} from "../src/shared/look.ts";
import { hairParts, glassesParts, outfitPts, extraMarkup, partSignature } from "../src/buddy/parts.ts";
import { migrate, DEFAULTS, type Settings } from "../src/shared/settings.ts";
import { setCustomSkins } from "../src/shared/skins.ts";

test("look defaults match the original buddy", () => {
  assert.deepEqual(LOOK_DEFAULTS, { hair: "default", glasses: "round", outfit: "tee", extra: "none", colors: {} });
  assert.equal(lookIsDefault(LOOK_DEFAULTS), true);
  assert.equal(DEFAULTS.look.hair, "default");
  assert.equal(DEFAULTS.character, "builtin");
});

test("normalizeLook repairs unknown parts and bad colours", () => {
  const look = normalizeLook({ hair: "mohawk", glasses: "square", outfit: "hoodie", extra: "halo", colors: { hair: "#abc", skin: "red", shirt: "#112233" } });
  assert.equal(look.hair, "default");
  assert.equal(look.glasses, "square");
  assert.equal(look.outfit, "hoodie");
  assert.equal(look.extra, "halo");
  assert.equal(look.colors.hair, "#abc");
  assert.equal(look.colors.skin, undefined);
  assert.equal(look.colors.shirt, "#112233");
});

test("settings migrate persists a custom look and fills missing defaults", () => {
  const blank = migrate({ ...DEFAULTS, look: undefined as any, character: "" } as Settings, {});
  assert.equal(blank.look.glasses, "round");
  assert.equal(blank.character, "builtin");
  const saved = migrate({ ...DEFAULTS, look: { hair: "spiky", glasses: "none", outfit: "sweater", extra: "cat", colors: { hair: "#112233" } }, character: "Pip" } as Settings, { look: { hair: "spiky" }, character: "Pip" });
  assert.equal(saved.look.hair, "spiky");
  assert.equal(saved.look.glasses, "none");
  assert.equal(saved.character, "pip");
});

test("colour reset returns to the active skin palette", () => {
  setCustomSkins([]);
  const look = normalizeLook({ colors: { hair: "#010101", shirt: "#020202" } });
  const reset = resetLookColors(look);
  assert.deepEqual(reset.colors, {});
  assert.equal(paletteWithLook("color", reset).shirt, "#6fa8dc");
  assert.equal(paletteWithLook("color", look).hair, "#010101");
});

test("save as skin writes the merged palette", () => {
  const pack = lookAsSkin("my-look", "My look", "ink", normalizeLook({ colors: { accent: "#ff00aa" } }));
  assert.equal(pack.palette.accent, "#ff00aa");
  assert.equal(pack.palette.ink, "#161313");
});

test("rig part presets are distinct and complete", () => {
  const hairs = HAIR_STYLES.map((id) => partSignature("hair", id));
  assert.equal(new Set(hairs).size, HAIR_STYLES.length);
  assert.equal(hairParts("bald").hair.length, 0);
  assert.equal(hairParts("bald").lag, 0);
  assert.ok(hairParts("long").lag > hairParts("short").lag);
  assert.ok(hairParts("default").tufts[0].pts.length >= 3);
  assert.equal(glassesParts("none").hidden, true);
  assert.equal(glassesParts("shades").filled, true);
  assert.equal(glassesParts("round").lenses.length, 2);
  assert.notEqual(outfitPts("hoodie")[0][0], outfitPts("tee")[0][0]);
  assert.equal(extraMarkup("none"), "");
  assert.match(extraMarkup("cat"), /look-extra/);
  assert.equal(new Set(GLASSES_STYLES.map((id) => partSignature("glasses", id))).size, GLASSES_STYLES.length);
  assert.equal(new Set(OUTFITS.map((id) => partSignature("outfit", id))).size, OUTFITS.length);
  assert.equal(new Set(EXTRAS.map((id) => partSignature("extra", id))).size, EXTRAS.length);
});
