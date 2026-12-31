// The real buddy in a box of the panel: Settings → Him → His looks, wearing what you pick as you pick it, and the
// window's own corner (him.ts). Loaded on demand, and his loop stops while he can't be seen.
import "../buddy/rig.css";
import { Buddy } from "../buddy/buddy";
import { registerCore } from "../buddy/anims/core";
import { registerPlay } from "../buddy/anims/play";
import { registerWork } from "../buddy/anims/work";
import { registerLife } from "../buddy/anims/life";
import { registerDesk } from "../buddy/anims/desk";
import { registerPlace } from "../buddy/anims/place";
import type { PoseId } from "../buddy/anims/poses";
import { still } from "../shared/stillness";
import { CX, GROUND } from "../buddy/rig";
import { type Settings } from "../shared/settings";
import { resolveSkin } from "../shared/skins";
import { applyLookVars, normalizeLook } from "../shared/look";
import { findCharacter, resolveCharacterId } from "../shared/characters";

type Look = Pick<Settings, "skin" | "accessory" | "outline" | "size" | "look" | "character">;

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
  destroy: () => void;
}

export function mountPreview(box: HTMLElement): Preview {
  // his colours go on this box, not on :root: the panel has an --ink and a --hair of its own
  const stage = document.createElement("div");
  stage.id = "stage";
  box.appendChild(stage);
  const b = new Buddy(stage);
  registerCore(b); registerPlay(b); registerWork(b); registerLife(b); registerDesk(b); registerPlace(b);
  b.silent = true;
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
      b.setCharacter(findCharacter(resolveCharacterId(l.character)) ?? null);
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
    destroy: () => { b.setHidden(true); ro.disconnect(); document.removeEventListener("mousemove", eyes); stage.remove(); },
  };
}
