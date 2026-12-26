// Built-in manga characters. Live drawing is the articulated rig; these packs
// only feed the picker, catalog tests, and a still fallback drawing.
import type { CharacterPack, CharAsset, CharState } from "./characters.ts";
import { CAST, CAST_IDS, DEFAULT_THUMB, type CastId } from "../buddy/cast.ts";

export { DEFAULT_THUMB };

function asset(markup: string): CharAsset {
  return { kind: "svg", mime: "image/svg+xml", src: markup };
}

function pack(id: CastId): CharacterPack {
  const def = CAST[id];
  const idle = asset(def.thumb);
  const states: CharacterPack["states"] = {};
  for (const k of ["idle", "walk", "working", "happy", "sleep", "alert"] as CharState[]) {
    states[k] = idle;
  }
  return { id, name: def.name, author: "Deskbud", version: "1.0.0", scale: 1.45, flipOnLeft: true, pixelated: false, states };
}

export const BUILTIN_CAST: CharacterPack[] = CAST_IDS.map(pack);

export const BUILTIN_CAST_IDS = BUILTIN_CAST.map((c) => c.id);

export function builtinCast(): CharacterPack[] {
  return BUILTIN_CAST;
}

export function findBuiltinCast(id: string | undefined | null): CharacterPack | undefined {
  if (!id) return undefined;
  return BUILTIN_CAST.find((c) => c.id === id);
}
