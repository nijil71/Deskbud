import { assetUrl, BEHAVIOR_ASSET_STATE, stateAsset, type CharacterPack } from "../shared/characters";
import { CHARACTER_STATE_LABELS, type CharacterState } from "../shared/character-state.ts";
import { alphaBounds, characterBounds, characterContains, characterHitRects, fittedCharacterRect, localCharacterRect, normalizeCharacterGeometry, type CharacterPoint, type CharacterRect, type CharacterTransform } from "../shared/character-geometry.ts";
import { still } from "../shared/stillness";
import { CX, GROUND } from "./rig";
import type { Pose } from "./pose";
const EMPTY: CharacterRect = { x: 0, y: 0, w: 0, h: 0 };
const FULL: CharacterRect = { x: 0, y: 0, w: 1, h: 1 };
const SAMPLE_SIZE = 128;
const POSTER_SIZE = 512;
export class SpriteView {
  readonly el: HTMLImageElement;
  private pack: CharacterPack | null = null;
  private geometry = normalizeCharacterGeometry(undefined);
  private state: CharacterState | null = null;
  private source = "";
  private loaded = false;
  private frozen = false;
  private reduced = false;
  private ink: CharacterRect = EMPTY;
  constructor(host: HTMLElement) {
    this.el = document.createElement("img"); this.el.className = "sprite"; this.el.alt = ""; this.el.draggable = false; this.el.hidden = true;
    this.el.onload = this.imageLoaded; this.el.onerror = this.imageFailed; host.appendChild(this.el);
  }
  get active(): boolean { return this.pack !== null; }
  get ready(): boolean { return this.loaded; }
  get touchesFrame(): boolean { return this.loaded && this.ink.w > 0 && this.ink.h > 0 && (this.ink.x < 0.01 || this.ink.y < 0.01 || this.ink.x + this.ink.w > 0.99 || this.ink.y + this.ink.h > 0.99); }
  setPack(pack: CharacterPack | null): void {
    this.pack = pack; this.el.hidden = !pack; this.source = ""; this.state = null; this.loaded = false; this.ink = EMPTY;
    if (!pack) { this.el.removeAttribute("src"); return; }
    this.geometry = normalizeCharacterGeometry(pack.geometry);
    this.el.style.width = `${this.geometry.width}px`; this.el.style.height = `${this.geometry.height}px`; this.el.style.left = "0px"; this.el.style.top = "0px"; this.el.style.transformOrigin = "0 0";
    this.el.classList.toggle("pixel", pack.pixelated); this.paint("neutral");
  }
  render(pose: Pose, state: CharacterState): void {
    if (!this.pack) return;
    this.paint(state);
    const transform = this.transform(pose), geometry = this.geometry;
    this.el.style.transform = `translate(${transform.x}px, ${transform.y}px) rotate(${transform.rotation}deg) scale(${transform.scaleX}, ${transform.scaleY}) translate(${-geometry.width * geometry.anchor.x}px, ${-geometry.height * geometry.anchor.y}px)`;
  }
  bbox(pose: Pose): CharacterRect { return characterBounds(this.localRect(), this.transform(pose)); }
  hitRects(pose: Pose): CharacterRect[] { return characterHitRects(this.localRect(), this.transform(pose)); }
  contains(pose: Pose, point: CharacterPoint): boolean { return characterContains({ point, rect: this.localRect(), transform: this.transform(pose) }); }
  private transform(pose: Pose): CharacterTransform {
    const face = pose.face < 0 && this.pack?.flipOnLeft ? -1 : 1, scale = this.pack?.scale ?? 1;
    return { x: CX + pose.x, y: GROUND + pose.y, rotation: pose.rot, scaleX: pose.sx * face * scale, scaleY: pose.sy * scale };
  }
  private localRect(): CharacterRect {
    if (!this.pack || !this.loaded) return EMPTY;
    return localCharacterRect({ geometry: this.geometry, fitted: fittedCharacterRect(this.geometry, { width: this.el.naturalWidth, height: this.el.naturalHeight }), ink: this.ink });
  }
  private imageLoaded = (): void => {
    if (!this.pack) return;
    this.loaded = true; this.el.style.visibility = "visible";
    try {
      const canvas = document.createElement("canvas"); canvas.width = SAMPLE_SIZE; canvas.height = SAMPLE_SIZE;
      const context = canvas.getContext("2d", { willReadFrequently: true });
      if (!context) { this.ink = FULL; return; }
      context.drawImage(this.el, 0, 0, SAMPLE_SIZE, SAMPLE_SIZE); this.ink = alphaBounds(context.getImageData(0, 0, SAMPLE_SIZE, SAMPLE_SIZE));
      if (still() && !this.frozen) {
        const poster = document.createElement("canvas"), scale = Math.min(1, POSTER_SIZE / Math.max(this.el.naturalWidth, this.el.naturalHeight));
        poster.width = Math.max(1, Math.round(this.el.naturalWidth * scale)); poster.height = Math.max(1, Math.round(this.el.naturalHeight * scale));
        const drawing = poster.getContext("2d"); if (!drawing) return;
        drawing.drawImage(this.el, 0, 0, poster.width, poster.height); this.frozen = true; this.el.src = poster.toDataURL("image/png");
      }
    } catch { this.ink = FULL; }
  };
  private imageFailed = (): void => { this.loaded = false; this.ink = EMPTY; this.el.style.visibility = "hidden"; };
  private paint(state: CharacterState): void {
    if (!this.pack || (state === this.state && this.reduced === still())) return;
    this.state = state; this.el.alt = `${this.pack.name}: ${CHARACTER_STATE_LABELS[state]}`;
    const source = assetUrl(stateAsset(this.pack, BEHAVIOR_ASSET_STATE[state])), reduced = still();
    if (source === this.source && reduced === this.reduced) return;
    this.source = source; this.reduced = reduced; this.loaded = false; this.frozen = false; this.ink = EMPTY; this.el.style.visibility = "hidden"; this.el.src = source;
  }
}
