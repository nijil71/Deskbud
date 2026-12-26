// Settings → Buddy: the real buddy, wearing what you pick as you pick it. Loaded only when that section
// opens (panel.ts imports it on demand), and his loop stops when you leave it.
import "../buddy/rig.css";
import { Buddy } from "../buddy/buddy";
import { registerCore } from "../buddy/anims/core";
import { registerPlay } from "../buddy/anims/play";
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
  registerCore(b); registerPlay(b);
  b.silent = true;
  let size = 1, at = { x: 0, y: 0 };

  const place = () => {
    const k = K * size;
    at = { x: box.clientWidth / 2 - CX * k, y: box.clientHeight - 20 - GROUND * k };
    stage.style.transform = `translate(${at.x}px, ${at.y}px) scale(${k})`;
    b.world.size = k;
  };
  const ro = new ResizeObserver(place);
  ro.observe(box);

  /** his eyes follow the pointer, like on the taskbar */
  const eyes = (e: MouseEvent) => {
    const dpr = window.devicePixelRatio || 1, k = K * size, r = box.getBoundingClientRect();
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
    show: (on) => b.setHidden(!on),
    destroy: () => { b.setHidden(true); ro.disconnect(); document.removeEventListener("mousemove", eyes); stage.remove(); },
  };
}
