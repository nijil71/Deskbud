// The real buddy in a box of the panel: Settings → Him → His looks, wearing what you pick as you pick it, and the
// window's own corner (him.ts). Loaded on demand, and his loop stops while he can't be seen.
import "../buddy/rig.css";
import { type Action, Buddy } from "../buddy/buddy";
import { registerCore } from "../buddy/anims/core";
import { registerPlay } from "../buddy/anims/play";
import { registerWork } from "../buddy/anims/work";
import { registerLife } from "../buddy/anims/life";
import { registerDesk } from "../buddy/anims/desk";
import { registerPlace } from "../buddy/anims/place";
import { registerVoice, type VoiceState } from "../buddy/anims/voice";
import type { Pose } from "../buddy/pose";
import type { CharacterState } from "../shared/character-state.ts";
import type { CharacterPack } from "../shared/characters";
import type { PoseId } from "../buddy/anims/poses";
import { still } from "../shared/stillness";
import { CX, GROUND } from "../buddy/rig";
import { type Settings } from "../shared/settings";
import { resolveSkin } from "../shared/skins";
import { applyLookVars, normalizeLook } from "../shared/look";
import { findCharacter, resolveCharacterId } from "../shared/characters";

type Look = Pick<Settings, "skin" | "accessory" | "outline" | "size" | "look" | "character"> & { pack?: CharacterPack };

/** rig px → CSS px at size 1: small enough that the largest size still fits the card */
const K = 0.62;

export interface Preview {
  /** draw him with this look; `react`: what he does about it */
  look: (l: Look, react?: "skin" | "hat" | "size") => void;
  /** hold this pose (standing, with less motion) */
  act: (pose: PoseId) => void;
  /** how big he is drawn, and how far his feet are from the box's bottom edge */
  fit: (k: number, floor: number) => void;
  /** run only while he can be seen */
  show: (on: boolean) => void;
  state: (state: CharacterState) => void;
  orientation: (options: { left: boolean; rotation: number }) => void;
  inspect: () => { loaded: boolean; touchesFrame: boolean };
  destroy: () => void;
}

export function mountPreview(box: HTMLElement): Preview {
  // his colours go on this box, not on :root: the panel has an --ink and a --hair of its own
  const stage = document.createElement("div");
  stage.id = "stage";
  box.appendChild(stage);
  const b = new Buddy(stage);
  registerCore(b); registerPlay(b); registerWork(b); registerLife(b); registerDesk(b); registerPlace(b); registerVoice(b);
  b.silent = true;
  let rotation = 0;
  b.register("characterPreview", (state: CharacterState): Action => {
    const voiceStates: Partial<Record<CharacterState, VoiceState>> = { listening: "listen", thinking: "think", working: "do", success: "done", failure: "huh" };
    const voiceState = voiceStates[state];
    const pose: PoseId = state === "resting" ? "sleep" : state === "permission" || state === "attention" ? "ask" : "wave";
    const source = voiceState ? b.make("voice", { get: () => ({ state: voiceState, level: 0 }), calm: true }) : state === "neutral" || state === "walking" ? b.make("idle") : b.make("menuHold", { pose });
    if (!source) throw new Error("Character preview action unavailable");
    const update = (buddy: Buddy, time: number, delta: number, target: Pose): void => {
      source.update(buddy, still() ? 2 : time, still() ? 0 : delta, target);
      if (state === "walking" && !still()) {
        target.lL1 = Math.sin(time * 6) * 22; target.lR1 = -target.lL1;
        target.aL1 = -target.lL1 * 0.5; target.aR1 = -target.lR1 * 0.5;
      }
      target.rot += rotation;
    };
    return { ...source, name: "characterPreview", characterState: state, dur: Infinity, priority: 1, blend: still() ? 0 : 0.14, fps: still() ? "low" : "mid", update };
  });
  let size = 1, base = K, floor = 20, at = { x: 0, y: 0 };

  const place = () => {
    const k = base * size;
    at = { x: box.clientWidth / 2 - CX * k, y: box.clientHeight - floor - GROUND * k };
    stage.style.transform = `translate(${at.x}px, ${at.y}px) scale(${k})`;
    b.world.size = k;
  };
  const ro = new ResizeObserver(place);
  ro.observe(box);

  /** his eyes follow the pointer, like on the taskbar */
  const eyes = (e: MouseEvent) => {
    const dpr = window.devicePixelRatio || 1, k = base * size, r = box.getBoundingClientRect();
    const left = e.screenX - e.clientX + r.left, top = e.screenY - e.clientY + r.top;
    b.world.fx = (left + at.x + CX * k) * dpr;
    b.world.fy = (top + at.y + GROUND * k) * dpr;
    b.setCursor(e.screenX * dpr, e.screenY * dpr);
  };
  document.addEventListener("mousemove", eyes);

  b.start();
  return {
    look: (l, react) => {
      const skin = resolveSkin(l.skin);
      const look = normalizeLook(l.look);
      applyLookVars(box, skin.id, look);
      b.setSkinLayers(skin.layers);
      b.setLook(look);
      b.setCharacter(l.pack ?? findCharacter(resolveCharacterId(l.character)) ?? null);
      box.classList.toggle("no-outline", !l.outline);
      b.hat = l.accessory === "auto" || l.accessory === "none" ? "" : l.accessory;
      size = l.size;
      place();
      if (react === "skin") void b.play("turn", undefined, { force: true });
      else if (react === "hat") void b.play("fixGlasses", undefined, { force: true });
      else if (react === "size") void b.play("hop", undefined, { force: true });
      b.wake();
    },
    act: (pose) => void b.play("menuHold", still() ? undefined : { pose, away: 1 }, { force: true }),
    fit: (k, f) => { base = k; floor = f; place(); },
    show: (on) => b.setHidden(!on),
    state: (state: CharacterState): void => { void b.play("characterPreview", state, { force: true }); },
    orientation: (options: { left: boolean; rotation: number }): void => { rotation = options.rotation; b.facing = options.left ? -1 : 1; b.wake(); },
    inspect: (): { loaded: boolean; touchesFrame: boolean } => ({ loaded: !b.sprite.active || b.sprite.ready, touchesFrame: b.sprite.active && b.sprite.touchesFrame }),
    destroy: () => { b.setHidden(true); ro.disconnect(); document.removeEventListener("mousemove", eyes); stage.remove(); },
  };
}
