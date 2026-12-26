// Draws a custom character pack in the same stage as the built-in rig.
import { assetUrl, stateAsset, stateForAction, type CharacterPack, type CharState } from "../shared/characters";
import { CX, GROUND } from "./rig";
import type { Pose } from "./pose";

export class SpriteView {
  readonly el: HTMLImageElement;
  private pack: CharacterPack | null = null;
  private state: CharState = "idle";
  private src = "";

  constructor(host: HTMLElement) {
    this.el = document.createElement("img");
    this.el.className = "sprite";
    this.el.alt = "";
    this.el.draggable = false;
    this.el.hidden = true;
    host.appendChild(this.el);
  }

  get active() { return !!this.pack; }

  setPack(pack: CharacterPack | null) {
    this.pack = pack;
    this.el.hidden = !pack;
    this.state = "idle";
    this.src = "";
    if (!pack) {
      this.el.removeAttribute("src");
      return;
    }
    this.el.classList.toggle("pixel", pack.pixelated);
    this.paint("idle");
  }

  render(p: Pose, action: string, walking: boolean, sleeping: boolean) {
    if (!this.pack) return;
    const next = stateForAction(action, {
      walking,
      sleeping: sleeping || p.eyeMode === "closed",
      happy: p.mouth === "grin" || p.eyeMode === "happy" || p.eyeMode === "heart",
      alert: p.eyeMode === "wide",
    });
    this.paint(next);
    const face = p.face < 0 && this.pack.flipOnLeft ? -1 : 1;
    const k = this.pack.scale;
    const x = CX + p.x, y = GROUND + p.y;
    this.el.style.left = `${x}px`;
    this.el.style.top = `${y}px`;
    this.el.style.transform = `translate(-50%, -100%) rotate(${p.rot}deg) scale(${p.sx * face * k}, ${p.sy * k})`;
  }

  bbox(p: Pose) {
    const cx = CX + p.x, top = GROUND + p.y - 150 * (this.pack?.scale ?? 1);
    return { x: cx - 88, y: top, w: 176, h: GROUND + p.y - top + 8 };
  }

  private paint(state: CharState) {
    if (!this.pack) return;
    const asset = stateAsset(this.pack, state);
    const url = assetUrl(asset);
    if (url === this.src && state === this.state) return;
    this.state = state;
    this.src = url;
    this.el.src = url;
  }
}

