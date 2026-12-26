// The SVG puppet: built once, then posed every frame.
//
// v2 "deformer" rig — the techniques pro character tools (Rive / Live2D) use, done in code:
//  • the face is a soft surface: head, hair, glasses, nose and ears are re-drawn every frame through
//    one warp (3/4 head turn on a sphere, nod, squash & stretch about the chin, cheek puff, jaw drop)
//  • the head is jelly: a spring squashes it on landings and stretches it on jumps
//  • hair has physics: the mass lags behind motion, tufts bend along their length, a slight breeze
//  • mouths morph between shapes (springs) and lip-flap while a speech bubble is showing
//  • real eyelids (blink sweep, heavy lids, sad / determined slant) instead of squashing the eyeball
//  • soft shading: fringe shadow, head volume, chin shadow
import { blob, jitter, stroke, ellipsePts, boilBlob, type Pt } from "./shapes";
import { HAND_PROPS, HATS, SCENE } from "./props";
import { Spring, clamp, easeOutBack, type EyeMode, type Mouth, type Pose } from "./pose";
import { LOOK_DEFAULTS, normalizeLook, type LookCfg } from "../shared/look";
import { extraMarkup, glassesParts, hairParts, outfitDetail, outfitPts, type HairParts } from "./parts";
import { findCast, type CastDef } from "./cast";

export const W = 280, H = 400;
export const CX = 140, GROUND = 356;
export const HIP_Y = GROUND - 33;       // hips (body origin)
export const NECK = -40;                 // neck pivot, body coords
export const FACE = -58;                 // face centre above neck
export const SIT_Y = GROUND - HIP_Y;     // root offset that puts hips on the ground line
/** Built-in manga cast: higher hips and longer legs so the body reads about two heads tall. */
export const CAST_HIP = GROUND - 82;
export const CAST_LEG = 38;
export const CAST_HEAD = 0.72;
/** Cast head sits higher than Default so a short neck shows above the collar. */
export const CAST_NECK = -56;

const NS = "http://www.w3.org/2000/svg";
const el = (tag: string, attrs: Record<string, string | number> = {}, parent?: Element) => {
  const e = document.createElementNS(NS, tag);
  for (const k in attrs) e.setAttribute(k, String(attrs[k]));
  parent?.appendChild(e);
  return e as SVGElement;
};
let RIGS = 0;

// ------------------------------------------------------------------ geometry (head-local, face centre = 0,0)

const LENS_L = -28, LENS_R = 28, LENS_Y = 4;
const MOUTH_AT: [number, number] = [1, 37];
const HEAD_DEFAULT = ellipsePts(0, 0, 62, 57, 20);

const EYES: Record<EyeMode, string> = {
  normal: "", // built from outline + pupil + lid
  happy: `<path d="M-10 4 Q0 -8 10 4" class="ln"/>`,
  closed: `<path d="M-10 -1 Q0 8 10 -1" class="ln"/>`,
  dizzy: `<path d="M0 0 m-2 0 a2 2 0 1 1 4 0 a4 4 0 1 1 -8 0 a6 6 0 1 1 12 0 a8 8 0 1 1 -16 0" class="ln thin"/>`,
  wide: "",
  sad: `<path d="M-11 2 Q0 -8 11 2 Q0 12 -11 2z" class="eye-w"/><circle cx="0" cy="3" r="5" class="ink-f"/><path d="M-12 -6 L10 -10" class="ln"/>`,
  squint: `<path d="M-11 -2 L9 1 M-11 4 L9 1" class="ln"/>`,
  heart: `<path d="M0 8 C-14 -2 -8 -12 0 -5 C8 -12 14 -2 0 8z" fill="#e5484d" class="ln thin"/>`,
};

// Discrete mouths (special drawings). The everyday ones are parametric and morph — see PARAM.
const MOUTHS: Partial<Record<Mouth, string>> = {
  grin: `<path d="M-10 -3 Q0 -3 10 -3 Q8 10 0 10 Q-8 10 -10 -3z" class="ink-f"/><path d="M-6 6 Q0 3 6 6" stroke="#e5484d" stroke-width="3" fill="none"/>`,
  yawn: `<ellipse cx="0" cy="3" rx="8" ry="11" class="ink-f"/><ellipse cx="0" cy="8" rx="4" ry="3" fill="#e5484d"/>`,
  wavy: `<path d="M-9 0 q2.2 -3 4.5 0 t4.5 0 t4.5 0 t4.5 0" class="ln thin"/>`,
  tongue: `<path d="M-8 -2 Q0 6 8 -2" class="ln"/><path d="M-1 2 q3 8 6 0" fill="#e5484d" class="ln thin"/>`,
};
/** Morphing mouth targets: open (0..1), smile (-1 frown .. 1), round (0 wide .. 1 "o"). */
const PARAM: Partial<Record<Mouth, [number, number, number]>> = {
  o: [0.5, 0, 1], sip: [0.3, 0, 1], smile: [0, 0.9, 0], open: [1, 0.05, 0.65],
  flat: [0, 0, 0.1], frown: [0, -0.8, 0.1], shh: [0, -0.1, 0.4],
};

// ------------------------------------------------------------------ the rig

interface Limb { path: SVGElement; hand: SVGElement; prop: SVGElement; propId: string; ox: number; oy: number; l1: number; l2: number; layer: "front" | "back" | "behind"; halo: SVGElement; hpx: number; hpy: number; a: number; }
/** A face shape re-drawn through the deformer each frame, keeping 3 hand-drawn boil variants. */
interface Soft { el: SVGElement; v: Pt[][]; kind: "blob" | "stroke"; hair: number; dy?: number }

export class Rig {
  svg: SVGSVGElement;
  fx: SVGGElement;
  /** set by the engine while a speech bubble is up → lip flap */
  talking = false;
  private id = `rg${RIGS++}_`;
  private root!: SVGElement;
  private shadow!: SVGElement;
  private body!: SVGElement;
  private torso!: SVGElement;
  private head!: SVGElement;
  private features!: SVGElement;
  private hairG!: SVGElement;
  private earL!: SVGElement;
  private earR!: SVGElement;
  private glasses!: SVGElement;
  private glint!: SVGElement;
  private blush: SVGElement[] = [];
  private blushG!: SVGElement;
  private eyeG: SVGElement[] = [];
  private eyeModes: Record<string, SVGElement>[] = [];
  private pupils: SVGElement[] = [];
  private lidClip: SVGElement[] = [];
  private lidLine: SVGElement[] = [];
  private mouthG!: SVGElement;
  private mouthLine!: SVGElement;
  private mouthFill!: SVGElement;
  private mouthTongue!: SVGElement;
  private mouthModes: Record<string, SVGElement> = {};
  private hatG!: SVGElement;
  private overlayG!: SVGElement;
  private extraG!: SVGElement;
  private outfitG!: SVGElement;
  private shirtEl!: SVGElement;
  private skinAccG!: SVGElement;
  private skinHat = "";
  private look: LookCfg = { ...LOOK_DEFAULTS, colors: {} };
  private hairNow: HairParts = hairParts("default");
  private cast: CastDef | null = null;
  private hairBackG!: SVGElement;
  private bangsG!: SVGElement;
  private strandEls: SVGElement[] = [];
  private strandPts: Pt[][] = [];
  private neckG!: SVGElement;
  private castHatG!: SVGElement;
  private browG!: SVGElement;
  private eyewearG!: SVGElement;
  private shoes: SVGElement[] = [];
  private pockets: SVGElement[] = [];
  private pants: SVGPathElement[] = [];
  private sleeves: SVGPathElement[] = [];
  private castNeck!: SVGPathElement;
  private irisEls: SVGElement[] = [];
  private pupilDots: SVGElement[] = [];
  private lashEls: SVGElement[] = [];
  private headPts: Pt[] = HEAD_DEFAULT;
  private noseEl!: SVGElement;
  private beltEl!: SVGElement;
  private restFaceG!: SVGElement;
  private castCoreReady = false;
  private glassSoft: Soft[] = [];
  private shirtBoil = 0;
  private sceneG!: SVGElement;
  private chinShade!: SVGElement;
  private headClip!: SVGElement;
  private volume!: SVGElement;
  private fringe!: SVGElement;
  private shine!: SVGElement;
  private soft: Soft[] = [];
  private headSoft!: Soft;
  private hairSoft!: Soft;
  private tuftEls: SVGElement[] = [];
  private tuftV: Pt[][][] = [];
  private tufts: SVGElement[] = [];
  private legs: { path: SVGElement; foot: SVGElement; ox: number }[] = [];
  private arms: Limb[] = [];
  private armBack!: SVGElement;   // raised arms go behind the head
  private armFront!: SVGElement;
  private boilers: { el: SVGElement; d: string[] }[] = [];
  private boilI = 0;
  private sceneK = 1; private sceneWant = "";
  private cur = { eye: "", mouth: "", hat: "", scene: "", param: true };
  // secondary motion
  private tuftSpr = [new Spring(0, 90, 7), new Spring(0, 110, 8), new Spring(0, 95, 7)];
  private tuftTip = [new Spring(0, 55, 5), new Spring(0, 65, 5.5), new Spring(0, 58, 5)]; // looser: the tips lag
  private earSpr = new Spring(0, 140, 9);
  private glassSpr = new Spring(0, 160, 14);
  /** a held sign's board, swinging behind the fist (soft and underdamped: it wobbles to rest) */
  private signSwing = new Spring(0, 110, 7);
  private jelly = new Spring(0, 380, 11);     // head squash (+) / stretch (−)
  private hairX = new Spring(0, 55, 6);      // hair lag (px at the top of the hair)
  private hairY = new Spring(0, 75, 7);
  private mOpen = new Spring(0.5, 520, 40);
  private mSmile = new Spring(0, 520, 40);
  private mRound = new Spring(1, 520, 40);
  private viseme = { t: 0, open: 0.4, round: 0.5 };
  private prev = { head: 0, y: 0, x: 0, lookX: 0 };
  private glintT = 1;
  private t = 0;
  // current deformation
  private D = { turn: 0, nod: 0, sq: 0, puff: 0, jaw: 0, hx: 0, hy: 0 };

  constructor(host: HTMLElement) {
    this.svg = el("svg", { viewBox: `0 0 ${W} ${H}`, width: W, height: H, class: "rig" }) as SVGSVGElement;
    host.appendChild(this.svg);
    this.build();
    this.fx = el("g", { class: "fx" }, this.svg) as SVGGElement;
  }

  private boil(e: SVGElement, d: string[]) { e.setAttribute("d", d[0]); this.boilers.push({ el: e, d }); }
  private softShape(e: SVGElement, pts: Pt[], amt: number, seed: number, kind: Soft["kind"] = "blob", hair = 0, dy = 0) {
    const s: Soft = { el: e, v: [0, 1, 2].map((i) => (i === 0 ? pts : jitter(pts, amt, seed * 31 + i * 977))), kind, hair, dy };
    this.soft.push(s);
    return s;
  }

  private build() {
    const s = this.svg;
    const id = this.id;
    const defs = el("defs", {}, s);
    this.shadow = el("ellipse", { cx: CX, cy: GROUND + 1, rx: 30, ry: 5, class: "shadow" }, s);
    this.root = el("g", {}, s);
    this.body = el("g", {}, this.root);

    // legs (behind torso). Outline ("halo"): a live copy of the thin dark parts (legs, feet, arms,
    // hair) drawn just behind them, wider and in the paper colour, so he doesn't vanish on a
    // dark wallpaper. <use> mirrors the original's shape every frame for free; CSS recolours it.
    const legHalo = el("g", { class: "halo" }, this.body);
    for (const [i, ox] of [-9, 9].entries()) {
      const path = el("path", { class: "leg", id: `${id}leg${i}` }, this.body);
      const foot = el("ellipse", { rx: 8.5, ry: 5.2, class: "ink-f", id: `${id}foot${i}` }, this.body);
      const shoe = el("g", { class: "cast-shoe" }, this.body);
      const pocket = el("g", { class: "cast-pocket" }, this.body);
      const pants = el("path", { class: "cast-pants" }, this.body) as SVGPathElement;
      pants.style.display = "none";
      this.pants.push(pants);
      el("use", { href: `#${id}leg${i}` }, legHalo);
      el("use", { href: `#${id}foot${i}` }, legHalo);
      this.legs.push({ path, foot, ox });
      this.shoes.push(shoe);
      this.pockets.push(pocket);
    }

    this.torso = el("g", {}, this.body);
    this.shirtEl = el("path", { class: "shirt" }, this.torso);
    this.shirtBoil = this.boilers.length;
    this.boil(this.shirtEl, boilBlob(outfitPts("tee"), 0.7, 3));
    // shading: shirt side + chin shadow (light comes from the top-left)
    el("path", { d: "M10 -40 Q19 -22 21 -3 L12 -2 Q13 -22 6 -40z", fill: "#000", opacity: 0.07 }, this.torso);
    this.chinShade = el("ellipse", { cx: 0, cy: -39, rx: 15, ry: 4.5, fill: "#000", opacity: 0.16 }, this.torso);
    this.castNeck = el("path", { class: "cast-throat", d: "M-5 -63.5 Q-5.4 -60 -4.8 -57.2 L4.8 -57.2 Q5.4 -60 5 -63.5 Z" }, this.torso) as SVGPathElement;
    this.castNeck.style.display = "none";
    this.outfitG = el("g", { class: "outfit" }, this.torso);
    this.outfitG.innerHTML = outfitDetail("tee");
    this.neckG = el("g", { class: "cast-neck" }, this.torso);
    this.beltEl = el("path", { d: "M-22 -4 H22", class: "ln", "stroke-width": 5 }, this.torso);
    this.sceneG = el("g", { class: "scene" }, this.torso);
    this.skinAccG = el("g", { class: "skin-acc" }, this.torso);

    // head
    this.armBack = el("g", {}, this.torso);
    this.head = el("g", {}, this.torso);
    this.hairBackG = el("g", { class: "cast-hair-back", transform: `translate(0,${FACE})` }, this.head);
    const face = el("g", { transform: `translate(0,${FACE})` }, this.head);
    this.earL = el("g", {}, face);
    this.earR = el("g", {}, face);
    for (const [g, sx] of [[this.earL, -1], [this.earR, 1]] as const) {
      const ear = el("path", { class: "skin" }, g);
      this.boil(ear, boilBlob(ellipsePts(sx * 62, 8, 13, 16, 10), 0.6, sx + 5));
      el("path", { d: `M${sx * 58} 0 q${sx * 9} -2 ${sx * 8} 8 q${-sx * 1} 6 ${-sx * 6} 6`, class: "ln thin" }, g);
    }
    const headEl = el("path", { class: "skin head" }, face);
    this.headSoft = this.softShape(headEl, HEAD_DEFAULT, 0.9, 11);

    // soft shading, clipped to the (deforming) head
    const hc = el("clipPath", { id: `${id}head` }, defs);
    this.headClip = el("path", {}, hc);
    const shade = el("g", { "clip-path": `url(#${id}head)` }, face);
    this.volume = el("path", { fill: "#000", opacity: 0.055, "fill-rule": "evenodd" }, shade);
    this.fringe = el("path", { fill: "#000", opacity: 0.12 }, shade);

    this.features = el("g", {}, face);
    this.blushG = el("g", { opacity: 0 }, this.features);
    for (const sx of [-1, 1]) {
      const g = el("g", {}, this.blushG);
      el("ellipse", { cx: 0, cy: 0, rx: 9, ry: 5, class: "blush" }, g);
      el("path", { d: "M-5 2 l4 -6 M0 3 l4 -6 M5 2 l4 -6", class: "ln hair-ln" }, g);
      this.blush.push(g);
      void sx;
    }

    for (const [i] of [LENS_L, LENS_R].entries()) {
      const g = el("g", {}, this.features);
      this.eyeG.push(g);
      const clip = el("clipPath", { id: `${id}eye${i}` }, defs);
      el("ellipse", { rx: 12.5, ry: 10, cx: 0, cy: 0 }, clip);
      const lc = el("clipPath", { id: `${id}lid${i}` }, defs);
      this.lidClip.push(el("path", { d: "M-16 -16 H16 V16 H-16z" }, lc));
      const modes: Record<string, SVGElement> = {};
      const normal = el("g", {}, g);
      const lidded = el("g", { "clip-path": `url(#${id}lid${i})` }, normal);
      el("ellipse", { rx: 12.5, ry: 10, class: "eye-w" }, lidded);
      const pg = el("g", { "clip-path": `url(#${id}eye${i})` }, lidded);
      const pupil = el("g", {}, pg);
      const iris = el("circle", { r: 6.6, class: "ink-f" }, pupil);
      const dot = el("circle", { r: 1.8, cx: -2.2, cy: -2.2, fill: "var(--paper)" }, pupil);
      this.pupils.push(pupil);
      this.irisEls.push(iris);
      this.pupilDots.push(dot);
      this.lidLine.push(el("path", { class: "ln", "stroke-width": 3.2 }, normal));
      this.lashEls.push(el("path", { class: "ln cast-lash", "stroke-width": 3.4, opacity: 0 }, normal));
      modes.normal = normal;
      const wide = el("g", {}, g);
      el("ellipse", { rx: 14, ry: 12.5, class: "eye-w" }, wide);
      el("circle", { r: 3.6, class: "ink-f" }, wide);
      modes.wide = wide;
      for (const m of Object.keys(EYES) as EyeMode[]) {
        if (m === "normal" || m === "wide") continue;
        const mg = el("g", {}, g);
        mg.innerHTML = EYES[m];
        modes[m] = mg;
      }
      for (const k in modes) modes[k].style.display = "none";
      this.eyeModes.push(modes);
    }

    this.browG = el("g", { class: "cast-brows" }, this.features);
    this.glasses = el("g", {}, this.features);
    this.glint = el("path", { d: "M-44 -8 l10 -8 M-40 0 l14 -12 M12 -8 l10 -8 M16 0 l14 -12", class: "glint" }, this.glasses);
    this.eyewearG = el("g", { class: "cast-eyewear" }, this.features);
    this.applyGlasses();

    this.noseEl = el("path", { class: "ln thin" }, this.features);
    this.softShape(this.noseEl, [[-4, 18], [2, 15], [5, 20], [1, 25], [-2, 24]], 0.4, 4, "stroke");
    this.restFaceG = el("g", { class: "cast-rest" }, this.features);
    this.mouthG = el("g", {}, this.features);
    this.mouthLine = el("path", { class: "ln" }, this.mouthG);
    this.mouthFill = el("path", { class: "ink-f" }, this.mouthG);
    this.mouthTongue = el("ellipse", { fill: "#e5484d" }, this.mouthG);
    for (const m of Object.keys(MOUTHS) as Mouth[]) {
      const g = el("g", {}, this.mouthG);
      g.innerHTML = MOUTHS[m]!;
      g.style.display = "none";
      this.mouthModes[m] = g;
    }

    // hair over everything on the face (its outline just behind it)
    el("use", { href: `#${id}hair`, class: "halo" }, face);
    this.hairG = el("g", { id: `${id}hair` }, face);
    this.shine = el("path", { class: "shine-ln" }, el("g", { class: "shine" }, this.hairG));
    this.bangsG = el("g", { class: "cast-bangs" }, face);
    this.hatG = el("g", {}, face);
    this.castHatG = el("g", { class: "cast-hat" }, face);
    this.extraG = el("g", { class: "look-extra-g" }, face);
    this.overlayG = el("g", { class: "skin-overlay" }, face);
    this.applyHair();
    this.applyExtra();

    // arms last: in front of torso AND head, so hands can reach the face
    this.armFront = el("g", {}, this.torso);
    for (const [i, ox] of [-15, 15].entries()) {
      const halo = el("use", { href: `#${id}arm${i}`, class: "halo" }, this.armFront);
      const path = el("path", { class: "arm", id: `${id}arm${i}` }, this.armFront);
      const sleeve = el("path", { class: "cast-sleeve" }, this.armFront) as SVGPathElement;
      sleeve.style.display = "none";
      this.sleeves.push(sleeve);
      const hand = el("g", {}, this.armFront);
      el("circle", { r: 5.6, class: "hand" }, hand);
      const prop = el("g", {}, hand);
      this.arms.push({ path, hand, prop, propId: "", ox, oy: -36, l1: 16, l2: 15, layer: "front", halo, hpx: 0, hpy: 0, a: 0 });
    }
    this.torso.appendChild(this.neckG);
  }

  /** Advance the hand-drawn line boil (called ~8x/sec). */
  boilStep() {
    this.boilI = (this.boilI + 1) % 3;
    for (const b of this.boilers) b.el.setAttribute("d", b.d[this.boilI]);
  }

  private signWant = "";
  /** The words on the sign he's holding (holdSign). Kept until the sign is next in his hand. */
  setSceneText(text: string) {
    if (this.signWant === text) return;
    this.signWant = text;
    this.drawSign();
  }

  private drawSign(fresh = false) {
    const t = this.svg.querySelector<SVGTextElement>(".prop-picket .sign-text");
    if (!t || (!fresh && t.dataset.t === this.signWant)) return;
    const text = this.signWant;
    t.dataset.t = text;
    // fit the 78 px board: one line if it fits, else two lines split near the middle, then shrink
    const MAXW = 66;
    t.removeAttribute("font-size");
    t.removeAttribute("dy");
    t.textContent = text;
    // a lone symbol (📅, 💧, ⌨️) is the whole message: print it big
    if ([...text.replace(/️/g, "")].length <= 2 && !/[A-Za-z0-9]/.test(text)) { t.setAttribute("font-size", "26"); t.setAttribute("dy", "4"); return; }
    const w1 = t.getComputedTextLength?.() ?? 0;
    if (w1 <= MAXW) return;
    const words = text.split(" ");
    let lines = [text];
    if (words.length > 1) {
      let best = 1, bestDiff = Infinity;
      for (let i = 1; i < words.length; i++) {
        const d = Math.abs(words.slice(0, i).join(" ").length - words.slice(i).join(" ").length);
        if (d < bestDiff) { bestDiff = d; best = i; }
      }
      lines = [words.slice(0, best).join(" "), words.slice(best).join(" ")];
    }
    t.textContent = "";
    const two = lines.length > 1;
    if (two) t.setAttribute("font-size", "12.5");
    lines.forEach((ln, i) => {
      const s = document.createElementNS("http://www.w3.org/2000/svg", "tspan");
      s.setAttribute("x", "0");
      s.setAttribute("dy", i === 0 ? (two ? "-6" : "0") : "13");
      s.textContent = ln;
      t.appendChild(s);
    });
    const widest = Math.max(...Array.from(t.children).map((s) => (s as SVGTextContentElement).getComputedTextLength?.() ?? 0));
    if (widest > MAXW) t.setAttribute("font-size", String(Math.max(8, Math.floor((two ? 12.5 : 14) * (MAXW / widest)))));
  }

  /** The shapes that make up his silhouette as they are now, for the light behind him (aura.ts).
   *  `line`: drawn as a stroke this wide; without it, filled. */
  *outline(): Generator<{ el: SVGGraphicsElement; line?: number }> {
    const g = (el: Element) => el as SVGGraphicsElement;
    for (const L of this.legs) { yield { el: g(L.path), line: 11 }; yield { el: g(L.foot) }; }
    for (const A of this.arms) { yield { el: g(A.path), line: 9 }; yield { el: g(A.hand.firstElementChild!) }; }
    for (const e of this.torso.querySelectorAll(":scope > .shirt, .skin, .hair")) yield { el: g(e) };
    // a hat, or something in his hand
    for (const box of [this.hatG, this.arms[0].prop, this.arms[1].prop]) {
      for (const e of box.querySelectorAll("path, rect, circle, ellipse, line")) yield e.getAttribute("fill") === "none" || e.classList.contains("ln") ? { el: g(e), line: 4 } : { el: g(e) };
    }
  }

  /** Approximate hit box of the character (window CSS px). */
  bbox(p: Pose) {
    const hip = this.cast ? CAST_HIP : HIP_Y;
    const cx = CX + p.x, top = hip + p.y - (this.cast ? 210 : 140) * p.sy;
    return { x: cx - 88, y: top, w: 176, h: GROUND + p.y - top + (p.y > 10 ? 30 : 4) };
  }

  /** Being touched: an impulse into the secondary-motion springs (hair boing, head jiggle,
   *  glasses jump). k ≈ 1 is a normal tap. */
  impulse(part: "hair" | "head" | "glasses", k = 1) {
    const r = () => Math.random() - 0.5;
    if (part === "hair") {
      this.hairY.kick(-70 * k); this.hairX.kick(r() * 90 * k);
      this.tuftSpr.forEach((s, i) => s.kick(((i - 1) * 140 + r() * 200) * k));
      this.jelly.kick(2.5 * k);
    } else if (part === "head") this.jelly.kick(5 * k);
    else this.glassSpr.kick(-45 * k);
  }

  /** Where his hand is (box px), from the last drawn frame. `out` goes that much further along the
   *  forearm: the tip of a tool he's holding. */
  handPos(p: Pose, i: 0 | 1, out = 0): { x: number; y: number } {
    const A = this.arms[i], f = (p.face < 0 ? -1 : 1) * (0.86 + 0.14 * Math.abs(p.face));
    const hx = A.hpx - Math.sin(A.a) * out, hy = A.hpy + Math.cos(A.a) * out;
    const tr = (p.torso * Math.PI) / 180, rr = (p.rot * Math.PI) / 180;
    const x = (hx * Math.cos(tr) - hy * Math.sin(tr)) * p.sx * f;
    const y = (hx * Math.sin(tr) + hy * Math.cos(tr) + HIP_Y + p.hipY - GROUND) * p.sy;
    return { x: CX + p.x + x * Math.cos(rr) - y * Math.sin(rr), y: GROUND + p.y + x * Math.sin(rr) + y * Math.cos(rr) };
  }

  /** Screen-space (window CSS px) position of the head centre, for eye tracking. */
  headCenter(p: Pose) {
    const hip = this.cast ? CAST_HIP : HIP_Y;
    const face = this.cast ? FACE * CAST_HEAD : FACE;
    const neck = this.cast ? CAST_NECK : NECK;
    return { x: CX + p.x, y: hip + p.y + neck + face };
  }

  // ------------------------------------------------------------------ the deformer

  /** Face-space warp. `hair` = how much the point follows the hair lag. */
  private warp(x: number, y: number, hair = 0): [number, number] {
    const D = this.D;
    if (hair) { const w = clamp((-y - 6) / 80, 0, 1.4) * hair; x += D.hx * w; y += D.hy * w; }
    if (D.puff && y > 4) x += Math.sign(x) * D.puff * 4 * Math.min(1, (y - 4) / 30) * Math.min(1, Math.abs(x) / 48);
    if (D.jaw && y > 14) y += D.jaw * 6 * Math.min(1.2, (y - 14) / 43);
    // a sphere turning/nodding: the middle travels most, the silhouette edge barely moves
    const ux = Math.min(1, (x / 70) ** 2), uy = Math.min(1, (y / 66) ** 2);
    const far = x * D.turn < 0 ? 1 - Math.min(0.08, Math.abs(D.turn) * 0.009) : 1;
    x = x * far + D.turn * (1 - ux) * (1 - uy * 0.5);
    y += D.nod * (1 - uy) * (1 - ux * 0.5);
    // jelly squash about the chin
    x *= 1 + D.sq * 0.15;
    y = 57 + (y - 57) * (1 - D.sq * 0.13);
    return [x, y];
  }
  private wpts(pts: Pt[], hair: number, dy = 0): Pt[] {
    return pts.map((p) => { const [x, y] = this.warp(p[0], p[1] + dy, hair); return [x, y, p[2]] as Pt; });
  }

  private mouthPath(open: number, smile: number, round: number) {
    const f = (n: number) => Math.round(n * 10) / 10;
    const o = clamp(open, 0, 1.2), s = clamp(smile, -1, 1), r = clamp(round, 0, 1);
    const w = 8.5 - r * 4.3 + Math.max(0, s) * 1.6;
    if (o < 0.07) {
      const y0 = -s * 2.2, c = s * 7.5;
      return { line: `M${f(-w)} ${f(y0)}Q0 ${f(c)} ${f(w)} ${f(y0)}`, fill: "", tongue: 0, w, bot: 0 };
    }
    const h = o * 9.5, y0 = -s * 2;
    const top = y0 - s * 1.5 - h * 0.35, bot = h * 1.25 + Math.max(0, s) * 2.5;
    return {
      line: "", w, bot,
      fill: `M${f(-w)} ${f(y0)}Q0 ${f(top)} ${f(w)} ${f(y0)}Q${f(w * 0.95)} ${f(bot * 0.9)} 0 ${f(bot)}Q${f(-w * 0.95)} ${f(bot * 0.9)} ${f(-w)} ${f(y0)}Z`,
      tongue: o > 0.55 ? 1 : 0,
    };
  }

  render(p: Pose, dt: number) {
    const f = (n: number) => Math.round(n * 100) / 100;
    this.t += dt;
    this.stepScene(dt);
    // root: lean/squash around the feet
    // Front-facing character: never collapse to a sliver when turning. Snap the mirror at
    // zero and squash slightly (0.86..1) so a turn reads as a quick spin.
    const face = (p.face < 0 ? -1 : 1) * (0.86 + 0.14 * Math.abs(p.face));
    this.root.setAttribute(
      "transform",
      `translate(${f(CX + p.x)},${f(GROUND + p.y)}) rotate(${f(p.rot)}) scale(${f(p.sx * face)},${f(p.sy)}) translate(${-CX},${-GROUND})`,
    );
    const air = Math.max(0, -p.y);
    this.shadow.setAttribute("transform", `translate(${f(CX + p.x)},0) scale(${f(Math.max(0.3, 1 - air / 160))},1) translate(${-CX},0)`);
    this.shadow.setAttribute("opacity", String(f(Math.max(0, p.shadow * (1 - air / 220)))));

    const hip = this.cast ? CAST_HIP : HIP_Y;
    this.body.setAttribute("transform", `translate(${CX},${f(hip + p.hipY)})`);
    this.torso.setAttribute("transform", `rotate(${f(p.torso)})`);

    // legs (FK, rubber-hose curve). Forward(+) = towards facing direction.
    const legLen = this.cast ? CAST_LEG : 15;
    const legAng = [[p.lL1, p.lL2], [p.lR1, p.lR2]];
    this.legs.forEach((L, i) => {
      const [a1, a2] = legAng[i];
      const t1 = (-a1 * Math.PI) / 180, t2 = t1 + (a2 * Math.PI) / 180;
      const sx = this.cast ? (i ? 12 : -12) : L.ox, sy = -2;
      const ex = sx - Math.sin(t1) * legLen, ey = sy + Math.cos(t1) * legLen;
      const hx = ex - Math.sin(t2) * legLen, hy = ey + Math.cos(t2) * legLen;
      const cx = ex + (ex - (sx + hx) / 2) * 0.6, cy = ey + (ey - (sy + hy) / 2) * 0.6;
      L.path.setAttribute("d", `M${f(sx)} ${f(sy)}Q${f(cx)} ${f(cy)} ${f(hx)} ${f(hy)}`);
      const pants = this.pants[i];
      if (pants) {
        pants.style.display = this.cast ? "" : "none";
        if (this.cast) {
          const side = i ? 1 : -1;
          const thigh = this.cast.id === "sora" || this.cast.id === "ronin" ? 13.2 : 11.2;
          const kneeW = thigh - 2.1;
          const cuffW = thigh - 5.2;
          const stance = side * 3.2;
          const innerHip = sx - side * (thigh - 2.8);
          const outerHip = sx + side * thigh;
          pants.setAttribute("d", `M${f(innerHip)} ${f(3)} Q${f(ex - side * (kneeW - 1.8))} ${f(ey)} ${f(hx - side * (cuffW - 1.1) + stance)} ${f(hy - 1.4)} L${f(hx + side * cuffW + stance)} ${f(hy - 1.4)} Q${f(ex + side * kneeW + stance * 0.45)} ${f(ey - 1)} ${f(outerHip)} ${f(4)} Z`);
        }
      }
      const footTf = `translate(${f(hx + 3)},${f(hy + 1)}) rotate(${f((-t2 * 180) / Math.PI * 0.4)})`;
      L.foot.setAttribute("transform", footTf);
      this.shoes[i]?.setAttribute("transform", footTf);
      this.pockets[i]?.setAttribute("transform", `translate(${f(sx)},${f(sy)}) rotate(${f(-a1)})`);
    });

    // arms: out(+) for both sides
    const armAng = [[p.aL1, p.aL2, -1], [p.aR1, p.aR2, 1]];
    const props = [p.propL, p.propR];
    this.arms.forEach((A, i) => {
      const [a1, a2, side] = armAng[i];
      const t1 = (-side * a1 * Math.PI) / 180, t2 = t1 + (-side * a2 * Math.PI) / 180;
      const sx = this.cast ? (i ? 31 : -31) : A.ox, sy = this.cast ? -48 : A.oy;
      const l1 = this.cast ? 28 : A.l1, l2 = this.cast ? 26 : A.l2;
      let ex = sx - Math.sin(t1) * l1, ey = sy + Math.cos(t1) * l1;
      let hx = ex - Math.sin(t2) * l2, hy = ey + Math.cos(t2) * l2;
      // Chibi arms are far too short to get past the big head, so raised arms blend into a
      // rubber-hose "banzai": elbow out wide, hand popping up beside the hair.
      const r0 = Math.max(0, Math.min(1, (a1 - 80) / 35));
      const raise = r0 * r0 * (3 - 2 * r0);
      let toFace = false;
      if (raise > 0) {
        const phi = ((22 + (a2 - 34) + (a1 - 118) * 0.5) * Math.PI) / 180;
        // Folded back towards him (phi < 0) the hand comes to his brow, temple or eyes: shorter, seen
        // from the front, and the arm passes in front of his face instead of behind his head.
        toFace = phi < -0.2;
        const L = 54 + Math.min(0, (phi * 180) / Math.PI) * 0.25;
        const hr = (p.head * Math.PI) / 180, hc = Math.cos(hr), hs = Math.sin(hr);
        const neck = this.cast ? CAST_NECK : NECK;
        const toBody = (x: number, y: number): [number, number] => {
          const dy = y - neck;
          return [x * hc - dy * hs + p.headX, neck + x * hs + dy * hc + p.headY];
        };
        const [bex, bey] = toBody(side * 76, -74);
        const [bhx, bhy] = toBody(side * (76 + Math.sin(phi) * L), -74 - Math.cos(phi) * L);
        ex += (bex - ex) * raise; ey += (bey - ey) * raise;
        hx += (bhx - hx) * raise; hy += (bhy - hy) * raise;
      }
      // A raised arm tucks behind the head, but the hand and what it holds stay in front: a wave or a
      // scratch used to vanish into his hair. Only something like an umbrella goes behind, hand and all.
      const pid = props[i];
      const layer = HAND_PROPS[pid]?.behind ? "behind" : raise > 0.5 && !toFace ? "back" : "front";
      if (layer !== A.layer) {
        A.layer = layer;
        const g = layer === "front" ? this.armFront : this.armBack;
        g.appendChild(A.halo); // the outline travels with its arm, just behind it
        g.appendChild(A.path);
        if (this.sleeves[i]) g.appendChild(this.sleeves[i]);
        (layer === "behind" ? this.armBack : this.armFront).appendChild(A.hand);
      }
      const cx = ex + (ex - (sx + hx) / 2) * 0.5, cy = ey + (ey - (sy + hy) / 2) * 0.5;
      A.path.setAttribute("d", `M${f(sx)} ${f(sy)}Q${f(cx)} ${f(cy)} ${f(hx)} ${f(hy)}`);
      const sleeve = this.sleeves[i];
      if (sleeve) {
        sleeve.style.display = this.cast ? "" : "none";
        if (this.cast) {
          const dx = hx - sx, dy = hy - sy, len = Math.hypot(dx, dy) || 1;
          const ux = dx / len, uy = dy / len;
          let nx = -uy, ny = ux;
          const outward = sx >= 0 ? 1 : -1;
          if (nx * outward < 0) { nx = -nx; ny = -ny; }
          const sw = 8.2, ww = 5.2;
          // Inner shoulder tucks under the collar. The cap slopes down and out; it never rises into a flat pad.
          const innerX = sx - nx * (sw - 2.4), innerY = sy - ny * (sw - 2.4) + 6.2;
          const outerX = sx + nx * (sw + 0.6), outerY = sy + ny * (sw + 0.6) + 14.8;
          const crestX = (innerX + outerX) / 2 + nx * 1.2, crestY = (innerY + outerY) / 2 + 0.4;
          const outerCuffX = hx + nx * ww, outerCuffY = hy + ny * ww;
          const innerCuffX = hx - nx * (ww - 0.4), innerCuffY = hy - ny * (ww - 0.4);
          sleeve.setAttribute("d", `M${f(innerCuffX)} ${f(innerCuffY)} L${f(innerX)} ${f(innerY)} Q${f(crestX)} ${f(crestY)} ${f(outerX)} ${f(outerY)} Q${f((outerX + outerCuffX) / 2 + nx * 1.4)} ${f((outerY + outerCuffY) / 2 + ny * 1.4)} ${f(outerCuffX)} ${f(outerCuffY)} Q${f(hx + ux * 3.2)} ${f(hy + uy * 3.2)} ${f(innerCuffX)} ${f(innerCuffY)} Z`);
        }
      }
      A.hand.setAttribute("transform", `translate(${f(hx)},${f(hy)})`);
      if (pid !== A.propId) {
        A.propId = pid;
        const pr = HAND_PROPS[pid];
        A.prop.innerHTML = pr ? pr.svg : "";
        A.prop.setAttribute("class", `prop prop-${pid}`);
        if (pid === "picket") this.drawSign(true);
      }
      // the sign's board lags the fist: it swings against the hand's motion and wobbles to rest
      const sdt0 = Math.max(dt, 1 / 120);
      const vx = (hx - A.hpx) / sdt0, vy = (hy - A.hpy) / sdt0;
      A.hpx = hx; A.hpy = hy; A.a = t2;
      let swing = 0;
      if (pid === "picket") swing = this.signSwing.step(clamp(-vx * 0.06 * side + vy * 0.035, -16, 16), dt);
      if (pid && HAND_PROPS[pid]) {
        const upright = HAND_PROPS[pid].upright;
        const deg = (upright ? -p.torso : (t2 * 180) / Math.PI + 180) + swing;
        A.prop.setAttribute("transform", `rotate(${f(deg)}) scale(${side < 0 ? -1 : 1},1)`);
        if (pid === "picket") A.prop.querySelector(".sign-face")?.setAttribute("transform", `translate(0,-56) scale(${(side < 0 ? -1 : 1) * (p.face < 0 ? -1 : 1)},1)`);
      }
    });

    // ---------------------------------------------------------- secondary motion
    const sdt = Math.max(dt, 1 / 120);
    const dHead = (p.head - this.prev.head) / sdt;
    const dY = (p.y + p.hipY - this.prev.y) / sdt;
    const dX = (p.x - this.prev.x) / sdt;
    this.prev.head = p.head; this.prev.y = p.y + p.hipY; this.prev.x = p.x;
    const fs = Math.sign(p.face || 1);
    const drive = -dHead * 0.05 - dX * 0.03 * fs;
    // jelly head: stretch while moving fast vertically, squash with the body; the spring overshoots
    const jt = clamp(-Math.abs(dY) * 0.0016, -0.45, 0) + clamp((1 - p.sy) * 2.6, -0.4, 0.6);
    const sq = clamp(this.jelly.step(jt, dt), -0.5, 0.75);
    // hair lags behind motion, with a slow breeze so it's never frozen
    const lag = this.hairNow.lag;
    const hx = this.hairX.step((clamp(-dX * 0.012 * fs - dHead * 0.1, -9, 9) + Math.sin(this.t * 1.13) * 0.6 + Math.sin(this.t * 2.7) * 0.25) * lag, dt);
    const hy = this.hairY.step(clamp(-dY * 0.009, -7, 7) * lag, dt);
    const ear = this.earSpr.step(-dY * 0.01, dt);
    const gl = this.glassSpr.step(dY * 0.008, dt);

    // mouth springs (morph) + lip flap while talking
    const param = PARAM[p.mouth];
    let [to, ts, tr] = param ?? [0, 0, 0];
    if (param && this.talking) {
      this.viseme.t -= dt;
      if (this.viseme.t <= 0) {
        this.viseme.t = 0.07 + Math.random() * 0.07;
        const shut = Math.random() < 0.18;
        this.viseme.open = shut ? 0.05 : 0.25 + Math.random() * 0.7;
        this.viseme.round = Math.random();
      }
      to = this.viseme.open; tr = this.viseme.round * 0.8; ts = Math.max(ts, 0) * 0.6;
    }
    const mo = this.mOpen.step(to, dt), ms = this.mSmile.step(ts, dt), mr = this.mRound.step(tr, dt);
    const special = p.mouth === "grin" ? 0.6 : p.mouth === "yawn" ? 1.3 : 0;

    // deformation for this frame (every input is bounded: a bad value must never warp the face)
    const D = this.D;
    const ok = (v: number, lo: number, hi: number) => (Number.isFinite(v) ? clamp(v, lo, hi) : 0);
    D.turn = ok(p.lookX * 12, -12, 12); D.nod = ok(p.lookY * 6, -6, 6);
    D.sq = ok(sq, -0.5, 0.75); D.hx = ok(hx, -12, 12); D.hy = ok(hy, -9, 9);
    D.puff = ok((param ? Math.max(0, ms) * 0.8 : p.mouth === "grin" ? 1 : 0) + Math.max(0, p.blush) * 0.3, 0, 1.3);
    D.jaw = ok(param ? Math.max(0, mo - 0.3) * 0.9 : special, 0, 1.3);

    // ---------------------------------------------------------- the soft face
    for (const s of this.soft) {
      const pts = this.wpts(s.v[this.boilI], s.hair, s.dy);
      s.el.setAttribute("d", s.kind === "blob" ? blob(pts) : stroke(pts));
    }
    const headD = this.headSoft.el.getAttribute("d")!;
    this.headClip.setAttribute("d", headD);
    // volume: a soft crescent on the lower-right of the head (head minus itself shifted up-left)
    const shifted = blob(this.headSoft.v[this.boilI].map((q) => { const [x, y] = this.warp(q[0] - 7, q[1] - 7); return [x, y] as Pt; }));
    this.volume.setAttribute("d", headD + shifted);
    // fringe shadow: the hair shape dropped a few px onto the forehead
    if (this.hairNow.hair.length) this.fringe.setAttribute("d", blob(this.wpts(this.hairSoft.v[this.boilI], 1, 6)));
    else this.fringe.setAttribute("d", "");
    if (this.cast) {
      const lagX = D.hx, lagY = D.hy;
      this.hairBackG.setAttribute("transform", `translate(${f(lagX * 0.7)},${f(FACE + lagY * 0.7)})`);
      this.bangsG.setAttribute("transform", `translate(${f(lagX)},${f(lagY)})`);
      this.strandPts.forEach((pts, i) => {
        const warped = pts.map((p) => { const [x, y] = this.warp(p[0], p[1], 1); return [x, y] as Pt; });
        this.strandEls[i]?.setAttribute("d", stroke(warped));
      });
    } else {
      this.hairBackG.setAttribute("transform", `translate(0,${FACE})`);
      this.bangsG.removeAttribute("transform");
    }
    // hair shine
    let sh = "";
    for (const [x1, y1, x2, y2] of this.hairNow.shine) {
      const [a, b] = this.warp(x1, y1, 1), [c, d] = this.warp(x2, y2, 1);
      sh += `M${f(a)} ${f(b)}L${f(c)} ${f(d)}`;
    }
    this.shine.setAttribute("d", sh);
    // tufts: bend along their length (tip moves most), ride the hair lag and the squash
    this.tuftSpr.forEach((spr, i) => {
      const t = this.hairNow.tufts[i];
      if (!t || t.pts.length < 3 || !this.tufts[i]) return;
      const bend = clamp(spr.step(drive * (0.8 + i * 0.2) + dY * 0.02 * (i - 1), dt) + hx * 1.6, -32, 32);
      // follow-through: the outer half trails the base on a looser spring, so a quick move
      // whips the tip after the root instead of the whole tuft swinging as one stiff piece
      const whip = clamp(this.tuftTip[i].step(bend, dt) - bend, -20, 20);
      const [bx, by] = this.warp(t.at[0], t.at[1], 1);
      const rad = (bend * Math.PI) / 180, wrad = (whip * Math.PI) / 180;
      const pts = this.tuftV[i][this.boilI].map((q) => {
        const len = Math.min(1, Math.max(0, -q[1]) / 40); // tip (most negative y) bends most
        const a = rad * len + wrad * Math.max(0, len - 0.45) / 0.55, c = Math.cos(a), sn = Math.sin(a);
        const x = q[0] * (1 + sq * 0.15), y = q[1] * (1 - sq * 0.13);
        return [x * c - y * sn, x * sn + y * c, q[2]] as Pt;
      });
      this.tufts[i].setAttribute("transform", `translate(${f(bx)},${f(by)})`);
      this.tuftEls[i].setAttribute("d", blob(pts));
    });

    const hs = this.cast ? CAST_HEAD : 1;
    const neck = this.cast ? CAST_NECK : NECK;
    this.head.setAttribute("transform", `translate(0,${neck}) rotate(${f(p.head)}) translate(${f(p.headX)},${f(p.headY)}) scale(${hs})`);
    this.chinShade.setAttribute("cy", this.cast ? "-58.5" : "-39");
    this.chinShade.setAttribute("opacity", this.cast ? "0.22" : "0.16");
    this.chinShade.setAttribute("transform", `translate(${f(p.headX * 0.7 + D.turn * 0.3)},0) scale(${f(1 + sq * 0.15)},1)`);
    this.castNeck.style.display = this.cast ? "" : "none";
    // ears ride the warp, and swing opposite to the turn (they're behind the head → depth)
    for (const [g, sx, sgn] of [[this.earL, -62, -1], [this.earR, 62, 1]] as const) {
      const [wx, wy] = this.warp(sx, 8);
      g.setAttribute("transform", `translate(${f(wx - sx - D.turn * 0.35)},${f(wy - 8 + ear)}) rotate(${f(sgn * ear * 2)},${sx},8)`);
    }
    const [hatX, hatY] = this.warp(0, -88, 0.6);
    this.hatG.setAttribute("transform", `translate(${f(hatX)},${f(hatY + 88)})`);
    this.castHatG.setAttribute("transform", `translate(${f(hatX)},${f(hatY + 88)})`);
    this.castHatG.style.display = this.cast && !p.hat ? "" : "none";
    this.extraG.setAttribute("transform", `translate(${f(hatX)},${f(hatY + 88)})`);
    this.glasses.setAttribute("transform", `translate(0,${f(p.glassesY + gl)})`);
    this.glasses.style.display = this.cast || this.look.glasses === "none" ? "none" : "";
    const [bx, by] = this.warp(0, 0);
    this.browG.setAttribute("transform", `translate(${f(bx)},${f(by)})`);
    this.restFaceG.setAttribute("transform", `translate(${f(bx)},${f(by)})`);
    this.eyewearG.setAttribute("transform", `translate(${f(bx + D.turn * 0.35)},${f(by + p.glassesY * 0.3 + gl)})`);
    [[-42, 28], [42, 28]].forEach(([bx, by], i) => {
      const [x, y] = this.warp(bx, by);
      this.blush[i].setAttribute("transform", `translate(${f(x)},${f(y)})`);
    });

    // glasses glint when the head turns quickly
    const lx = p.lookX;
    if (Math.abs(lx - this.prev.lookX) > 0.06) this.glintT = 0;
    this.prev.lookX = lx;
    if (this.glintT < 1) {
      this.glintT = Math.min(1, this.glintT + dt * 2.5);
      this.glint.setAttribute("opacity", String(f(Math.sin(this.glintT * Math.PI) * 0.9)));
      this.glint.setAttribute("transform", `translate(${f((this.glintT - 0.5) * 16 + D.turn * 0.6)},0)`);
    } else this.glint.setAttribute("opacity", "0");

    // ---------------------------------------------------------- eyes with real lids
    // (a wide eye has no lid: half-way through a blink it was a squashed ring, so it just shuts and opens)
    const eyeKey = (p.eyeMode === "normal" && p.eyes < 0.1) || (p.eyeMode === "wide" && p.eyes < 0.55) ? "closed" : p.eyeMode;
    if (eyeKey !== this.cur.eye) {
      for (const modes of this.eyeModes) {
        if (modes[this.cur.eye]) modes[this.cur.eye].style.display = "none";
        modes[eyeKey].style.display = "";
      }
      this.cur.eye = eyeKey;
    }
    const open = clamp(p.eyes, 0, 1.08);
    const tilt = clamp(p.lidTilt, -1, 1);
    this.eyeG.forEach((g, i) => {
      const side = i ? 1 : -1;
      const [ex, ey] = this.warp(i ? LENS_R : LENS_L, LENS_Y);
      const narrow = 1 - Math.min(0.22, Math.max(0, -side * D.turn) * 0.022); // far eye foreshortens
      const sy = eyeKey === "wide" ? Math.max(0.85, open) : 1;
      g.setAttribute("transform", `translate(${f(ex)},${f(ey + p.glassesY * 0.3)}) scale(${f(narrow)},${f(sy)})`);
      if (eyeKey !== "normal") return;
      // lid height at the centre: open 1 → top of the eye, 0 → bottom; slant lowers the outer corner (sad)
      const yc = -10.6 + (1 - Math.min(1, open)) * 21;
      const yl = (x: number) => yc + tilt * 4.5 * ((x * side) / 12.5);
      this.lidClip[i].setAttribute("d", `M-16 ${f(yl(-16))}L16 ${f(yl(16))}L16 16L-16 16Z`);
      const showLid = open < 0.94 || Math.abs(tilt) > 0.08;
      if (showLid) {
        const hw = 12.5 * Math.sqrt(Math.max(0.04, 1 - (yc / 10.5) ** 2));
        this.lidLine[i].setAttribute("d", `M${f(-hw)} ${f(yl(-hw))}Q0 ${f(yc - 1.5)} ${f(hw)} ${f(yl(hw))}`);
        this.lidLine[i].setAttribute("opacity", "1");
      } else this.lidLine[i].setAttribute("opacity", "0");
    });
    const px = clamp(p.pupilX, -1, 1) * 5.5, py = clamp(p.pupilY, -1, 1) * 4;
    for (const pu of this.pupils) pu.setAttribute("transform", `translate(${f(px)},${f(py)})`);

    // ---------------------------------------------------------- mouth: morphing or special
    const [mx, my] = this.warp(MOUTH_AT[0], MOUTH_AT[1]);
    this.mouthG.setAttribute("transform", `translate(${f(mx)},${f(my)})`);
    const isParam = !!param;
    if (p.mouth !== this.cur.mouth || isParam !== this.cur.param) {
      if (this.mouthModes[this.cur.mouth]) this.mouthModes[this.cur.mouth].style.display = "none";
      if (!isParam && this.mouthModes[p.mouth]) this.mouthModes[p.mouth].style.display = "";
      this.cur.mouth = p.mouth; this.cur.param = isParam;
    }
    const restIdle = !!this.cast && !this.talking && (p.mouth === "flat" || p.mouth === "smile" || p.mouth === "o");
    this.restFaceG.style.display = restIdle ? "" : "none";
    if (restIdle) {
      this.mouthLine.style.display = "none";
      this.mouthFill.style.display = "none";
      this.mouthTongue.style.display = "none";
    } else if (isParam) {
      const m = this.mouthPath(mo, ms, mr);
      this.mouthLine.setAttribute("d", m.line || "M0 0");
      this.mouthLine.style.display = m.line ? "" : "none";
      this.mouthFill.setAttribute("d", m.fill || "M0 0");
      this.mouthFill.style.display = m.fill ? "" : "none";
      this.mouthTongue.style.display = m.tongue ? "" : "none";
      if (m.tongue) { this.mouthTongue.setAttribute("cx", "0"); this.mouthTongue.setAttribute("cy", String(f(m.bot * 0.68))); this.mouthTongue.setAttribute("rx", String(f(m.w * 0.5))); this.mouthTongue.setAttribute("ry", String(f(m.bot * 0.22))); }
    } else {
      this.mouthLine.style.display = "none"; this.mouthFill.style.display = "none"; this.mouthTongue.style.display = "none";
    }
    this.blushG.setAttribute("opacity", String(f(p.blush)));

    if (p.hat !== this.cur.hat) {
      this.cur.hat = p.hat;
      this.hatG.innerHTML = HATS[p.hat] || (p.hat ? "" : this.skinHat);
    }
  }

  /** Built-in character parts. Physics, expressions, hats and props stay the same. */
  setLook(raw: unknown) {
    this.look = normalizeLook(raw);
    if (this.cast) {
      this.applyCast();
      return;
    }
    this.applyHair();
    this.applyGlasses();
    this.applyOutfit();
    this.applyExtra();
  }

  getLook(): LookCfg { return this.look; }

  private dropSoft(list: Soft[]) {
    this.soft = this.soft.filter((s) => !list.includes(s));
  }

  private applyHair() {
    this.hairNow = hairParts(this.look.hair);
    if (this.hairSoft) this.dropSoft([this.hairSoft]);
    for (const g of this.tufts) g.remove();
    this.tufts = [];
    this.tuftEls = [];
    this.tuftV = [];
    this.hairG.querySelectorAll(":scope > g:not(.shine)").forEach((n) => n.remove());
    this.hairG.querySelectorAll(":scope > path.hair").forEach((n) => n.remove());
    const bald = this.look.hair === "bald" || !this.hairNow.hair.length;
    this.hairG.style.display = bald ? "none" : "";
    const hairPts = bald ? ([[-8, -70], [8, -70], [0, -62]] as Pt[]) : this.hairNow.hair;
    for (const t of this.hairNow.tufts) {
      const g = el("g", {}, this.hairG);
      const p = el("path", { class: "hair" }, g);
      this.tuftEls.push(p);
      this.tuftV.push([0, 1, 2].map((i) => (i === 0 ? t.pts : jitter(t.pts, 0.8, (t.at[0] + 50) * 31 + i * 977))));
      this.tufts.push(g);
      if (t.pts.length < 3) g.setAttribute("display", "none");
    }
    const hairEl = el("path", { class: "hair" }, this.hairG);
    this.hairG.appendChild(this.shine.parentElement!);
    this.hairSoft = this.softShape(hairEl, hairPts, 1.1, 21, "blob", 1);
  }

  private setHeadPts(pts: Pt[]) {
    this.headPts = pts;
    this.headSoft.v = [0, 1, 2].map((i) => (i === 0 ? pts : jitter(pts, 0.9, 11 * 31 + i * 977)));
  }

  private clearCastPaint() {
    this.svg.classList.remove("cast");
    for (const k of ["hair", "skin", "shirt", "pants", "accent", "ink", "paper", "sleeve", "iris"]) {
      this.svg.style.removeProperty(`--${k}`);
    }
    this.hairBackG.innerHTML = "";
    this.bangsG.innerHTML = "";
    this.neckG.innerHTML = "";
    this.castHatG.innerHTML = "";
    this.browG.innerHTML = "";
    this.eyewearG.innerHTML = "";
    this.strandEls = [];
    this.strandPts = [];
    this.hairG.querySelectorAll(":scope > path.cast-strand").forEach((n) => n.remove());
    for (const shoe of this.shoes) shoe.innerHTML = "";
    for (const pocket of this.pockets) pocket.innerHTML = "";
    for (const foot of this.legs) foot.foot.style.display = "";
    for (const pants of this.pants) pants.style.display = "none";
    for (const sleeve of this.sleeves) sleeve.style.display = "none";
    for (const arm of this.arms) {
      arm.path.style.display = "";
      arm.halo.style.display = "";
      arm.hand.querySelector("circle")?.setAttribute("r", "5.6");
    }
    this.castNeck.style.display = "none";
    this.chinShade.setAttribute("cy", "-39");
    this.chinShade.setAttribute("opacity", "0.16");
    for (const iris of this.irisEls) {
      iris.setAttribute("r", "6.6");
      iris.setAttribute("class", "ink-f");
      iris.removeAttribute("fill");
    }
    for (const dot of this.pupilDots) {
      dot.setAttribute("r", "1.8");
      dot.setAttribute("fill", "var(--paper)");
    }
    for (const lash of this.lashEls) lash.setAttribute("opacity", "0");
    this.setHeadPts(HEAD_DEFAULT);
    this.earL.style.display = "";
    this.earR.style.display = "";
    const shineG = this.shine.parentElement;
    if (shineG) shineG.style.display = "";
    this.noseEl.style.display = "";
    this.beltEl.style.display = "";
    this.restFaceG.innerHTML = "";
    this.restFaceG.style.display = "none";
    this.svg.querySelectorAll("path.hair").forEach((n) => n.classList.remove("cast-hair"));
  }

  private applyCast() {
    const c = this.cast;
    if (!c) return;
    this.svg.classList.add("cast");
    for (const [k, v] of Object.entries(c.colors)) this.svg.style.setProperty(`--${k}`, v);
    this.setHeadPts(c.head);
    this.hairNow = c.hair;
    if (this.hairSoft) this.dropSoft([this.hairSoft]);
    for (const g of this.tufts) g.remove();
    this.tufts = [];
    this.tuftEls = [];
    this.tuftV = [];
    this.hairG.querySelectorAll(":scope > g:not(.shine)").forEach((n) => n.remove());
    this.hairG.querySelectorAll(":scope > path.hair, :scope > path.cast-strand").forEach((n) => n.remove());
    this.hairG.style.display = "";
    for (const t of c.hair.tufts) {
      const g = el("g", {}, this.hairG);
      const p = el("path", { class: "hair" }, g);
      this.tuftEls.push(p);
      this.tuftV.push([0, 1, 2].map((i) => (i === 0 ? t.pts : jitter(t.pts, 0.8, (t.at[0] + 50) * 31 + i * 977))));
      this.tufts.push(g);
      g.setAttribute("display", "none");
    }
    const hairEl = el("path", { class: "hair" }, this.hairG);
    this.hairG.appendChild(this.shine.parentElement!);
    this.hairSoft = this.softShape(hairEl, c.hair.hair, 1.1, 21, "blob", 1);
    this.strandEls = [];
    this.strandPts = c.strands;
    for (const _ of c.strands) this.strandEls.push(el("path", { class: "cast-strand" }, this.hairG));
    this.hairBackG.innerHTML = c.hairBack;
    this.bangsG.innerHTML = c.bangs;
    const shineG = this.shine.parentElement;
    if (shineG) shineG.style.display = "none";
    const d = boilBlob(c.outfit, 0.22, 3);
    this.boilers[this.shirtBoil] = { el: this.shirtEl, d };
    this.shirtEl.setAttribute("d", d[this.boilI]);
    this.outfitG.innerHTML = c.outfitSvg;
    this.neckG.innerHTML = c.neckSvg;
    this.castNeck.style.display = "";
    this.earL.style.display = "none";
    this.earR.style.display = "none";
    this.castHatG.innerHTML = c.hatSvg;
    this.browG.innerHTML = c.brows;
    this.eyewearG.innerHTML = c.eyewearSvg;
    this.restFaceG.innerHTML = c.restFace;
    this.noseEl.style.display = "none";
    this.beltEl.style.display = "none";
    this.hairG.querySelectorAll("path.hair").forEach((n) => n.classList.add("cast-hair"));
    this.glasses.style.display = "none";
    this.extraG.innerHTML = "";
    for (const shoe of this.shoes) shoe.innerHTML = c.shoeSvg;
    for (const hand of this.arms) {
      hand.path.style.display = "none";
      hand.halo.style.display = "none";
      hand.hand.querySelector("circle")?.setAttribute("r", "4.6");
    }
    this.pockets[1].innerHTML = c.pocketSvg;
    this.pockets[0].innerHTML = "";
    for (const foot of this.legs) foot.foot.style.display = "none";
    for (const iris of this.irisEls) {
      iris.setAttribute("r", "5.4");
      iris.setAttribute("class", "");
      iris.setAttribute("fill", c.colors.iris);
    }
    for (const pupil of this.pupils) {
      if (!pupil.querySelector(".cast-core")) {
        el("circle", { r: 2.5, class: "cast-core ink-f" }, pupil);
      }
    }
    for (const dot of this.pupilDots) {
      dot.setAttribute("r", "1.5");
      dot.setAttribute("cx", "-1.8");
      dot.setAttribute("cy", "-2");
      dot.setAttribute("fill", "#fff");
    }
    for (const lash of this.lashEls) {
      lash.setAttribute("d", "M-12.2 1.2 Q0 -11.4 12.2 1.2");
      lash.setAttribute("opacity", "1");
    }
  }

  /** Built-in manga character on the live rig. `null` restores Default Deskbud. */
  setCast(id: string | null) {
    const next = findCast(id) ?? null;
    if (next?.id === this.cast?.id) {
      if (next) this.applyCast();
      return;
    }
    this.cast = next;
    if (!next) {
      this.clearCastPaint();
      this.setLook(this.look);
      return;
    }
    this.applyCast();
  }

  getCast(): string | null { return this.cast?.id ?? null; }

  private applyGlasses() {
    this.dropSoft(this.glassSoft);
    this.glassSoft = [];
    for (const n of [...this.glasses.childNodes]) if (n !== this.glint) n.remove();
    const g = glassesParts(this.look.glasses);
    this.glasses.style.display = g.hidden ? "none" : "";
    if (g.hidden) return;
    const cls = g.filled ? "glass fill" : "glass";
    for (const lens of g.lenses) {
      this.glassSoft.push(this.softShape(el("path", { class: cls }, this.glasses), lens, 0.6, 99, g.filled ? "blob" : "blob"));
    }
    g.extras.forEach((pts, i) => {
      this.glassSoft.push(this.softShape(el("path", { class: "glass" }, this.glasses), pts, 0.2, 3 + i, "stroke"));
    });
    this.glasses.appendChild(this.glint);
  }

  private applyOutfit() {
    const d = boilBlob(outfitPts(this.look.outfit), 0.7, 3);
    this.boilers[this.shirtBoil] = { el: this.shirtEl, d };
    this.shirtEl.setAttribute("d", d[this.boilI]);
    this.outfitG.innerHTML = outfitDetail(this.look.outfit);
  }

  private applyExtra() {
    this.extraG.innerHTML = extraMarkup(this.look.extra);
  }

  /** Custom pack layers: already-sanitised SVG fragments. Empty strings clear them. */
  setSkinLayers(layers: { overlay?: string; hat?: string; accessory?: string }) {
    this.skinHat = layers.hat || "";
    this.overlayG.innerHTML = layers.overlay || "";
    this.skinAccG.innerHTML = layers.accessory || "";
    this.cur.hat = "\0";
  }

  /** The big prop he's with (laptop, box, jetpack). It pops in and shrinks away over a few frames. */
  setScene(id: string) { this.sceneWant = id; }

  private stepScene(dt: number) {
    if (this.sceneWant !== this.cur.scene) {
      this.sceneK = this.cur.scene ? this.sceneK - dt / 0.12 : 0;
      if (this.sceneK <= 0) {
        this.sceneK = 0;
        this.cur.scene = this.sceneWant;
        this.sceneG.innerHTML = SCENE[this.sceneWant] || "";
      }
    } else if (this.sceneK < 1) this.sceneK = Math.min(1, this.sceneK + dt / 0.2);
    else return;
    const k = this.sceneK <= 0 ? 0.01 : easeOutBack(this.sceneK);
    this.sceneG.setAttribute("transform", `translate(0,-16) scale(${k.toFixed(3)}) translate(0,16)`);
  }
}
