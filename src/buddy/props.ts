// Hand-held props, hats and scene props, drawn in the same ink style.
// Hand props are authored around the hand centre (0,0) with +y pointing down.

const S = `stroke="var(--ink)" stroke-width="3.2" stroke-linejoin="round" stroke-linecap="round"`;
const P = `fill="var(--paper)"`;
const I = `fill="var(--ink)"`;
const A = `fill="var(--accent)"`;

export interface Prop { svg: string; upright: boolean;
  /** how far it reaches above his head (px): his speech bubble rises by this much, so it isn't drawn over it */
  lift?: number;
  /** drawn behind his head (an umbrella's pole) */
  behind?: boolean }

export const HAND_PROPS: Record<string, Prop> = {
  mug: { upright: true, svg: `
    <path d="M-9 -16 h16 v15 q0 6 -6 6 h-4 q-6 0 -6 -6z" ${P} ${S}/>
    <path d="M7 -12 q7 0 7 5 q0 5 -7 5" fill="none" ${S}/>
    <path d="M-7 -12 h12" ${S} stroke-width="1.6" opacity=".5"/>` },
  bottle: { upright: true, svg: `
    <rect x="-8" y="-32" width="16" height="36" rx="5" ${A} ${S}/>
    <rect x="-4.5" y="-39" width="9" height="7" rx="2" ${I}/>
    <path d="M-8 -17 h16" ${S} stroke-width="2"/>
    <path d="M-3.5 -27 v14" stroke="#fff" stroke-width="2.4" stroke-linecap="round" opacity=".55"/>` },
  book: { upright: true, svg: `
    <path d="M0 -20 q-12 -4 -22 0 v24 q10 -4 22 0z" ${P} ${S}/>
    <path d="M0 -20 q12 -4 22 0 v24 q-10 -4 -22 0z" ${P} ${S}/>
    <path d="M-17 -12 q7 -2 13 0 M-17 -6 q7 -2 13 0 M4 -12 q7 -2 13 0 M4 -6 q7 -2 13 0" fill="none" ${S} stroke-width="1.4"/>` },
  // your place (anims/place.ts): the book shut on its ribbon, and open where the ribbon lies
  bookShut: { upright: true, svg: `
    <rect x="-18" y="-25" width="36" height="29" rx="3" ${P} ${S}/>
    <path d="M-12 -25 v29" ${S} stroke-width="1.8"/>
    <path d="M3 -27 v26 l4.5 -4.5 l4.5 4.5 v-26z" ${A} ${S} stroke-width="2"/>` },
  bookPlace: { upright: true, svg: `
    <path d="M0 -25 q-15 -5 -28 0 v29 q13 -5 28 0z" ${P} ${S}/>
    <path d="M0 -25 q15 -5 28 0 v29 q-13 -5 -28 0z" ${P} ${S}/>
    <path d="M-22 -16 q8 -2 16 0 M-22 -9 q8 -2 16 0 M-22 -2 q8 -2 13 0 M6 -2 q8 -2 13 0" fill="none" ${S} stroke-width="1.5"/>
    <path d="M6 -16 h16 M6 -9 h11" stroke="var(--accent)" stroke-width="5" stroke-linecap="round" opacity=".55"/>
    <path d="M-3 -26 v39 l3 -3.5 l3 3.5 v-39z" ${A} ${S} stroke-width="1.8"/>` },
  newspaper: { upright: true, svg: `<g transform="translate(0,-4) scale(1.45,1.12)">
    <path d="M-30 -40 l29 3 v42 l-29 -3z" ${P} ${S} stroke-width="2.4"/>
    <path d="M30 -40 l-29 3 v42 l29 -3z" ${P} ${S} stroke-width="2.4"/>
    <path d="M-26 -33 l21 2.2" ${S} stroke-width="3.6"/>
    <path d="M-26 -25 l9 1 M-26 -20 l9 1 M-26 -15 l9 1 M-14 -24 l8 1 v9 l-8 -1z M-26 -9 l21 2.2 M-26 -4 l21 2.2" ${S} stroke-width="1.3"/>
    <path d="M5 -36.5 l21 -2.2 M5 -30 l21 -2.2 M5 -25 l21 -2.2 M5 -20 l13 -1.4 M5 -12 l21 -2.2 M5 -7 l21 -2.2 M5 -2 l15 -1.6" ${S} stroke-width="1.3"/></g>` },
  // a fan's foam finger: his arms are short, and this reads from across the room
  // (the index finger at the edge of a wide mitt, three curled ones beside it and a thumb: one finger
  // out of the middle of a fist says something else)
  finger: { upright: false, svg: `
    <path d="M-19 8 L-20 -54 q0 -10 9 -10 q9 0 9 10 L-2 -30 q10 -4 15 2 q9 0 9 8 q5 4 2 11 q1 7 -5 9 q-9 8 -20 7 q-18 2 -27 -9z" fill="#ffb224" ${S}/>
    <path d="M-2 -30 q-2 8 2 13 M13 -28 q-4 4 -3 9 M22 -20 q-6 2 -7 7 M24 -9 q-6 0 -8 4" fill="none" ${S} stroke-width="2.2"/>
    <path d="M-20 -14 q-11 -4 -14 -13 q-1 -7 6 -6 q5 1 8 8" fill="#ffb224" ${S}/>` },
  pencil: { upright: false, svg: `
    <path d="M-2 0 l0 -2 l20 -8 l3 6 l-20 8z" ${A} ${S} stroke-width="2.2"/>
    <path d="M18 -10 l6 -2 l-3 6z" ${I}/>` },
  paper: { upright: true, svg: `
    <path d="M-12 -24 h20 l6 6 v24 h-26z" ${P} ${S} stroke-width="2.6"/>
    <path d="M-7 -14 h14 M-7 -8 h14 M-7 -2 h9" ${S} stroke-width="1.5"/>` },
  folder: { upright: true, svg: `<g transform="translate(0,-14)">
    <path d="M-20 -16 h13 l4 5 h23 v25 h-40z" fill="#f4c542" ${S} stroke-width="2.6"/>
    <path d="M-20 -6 h40" ${S} stroke-width="1.6"/></g>` },
  link: { upright: true, svg: `<g transform="translate(0,-16)">
    <rect x="-22" y="-12" width="44" height="22" rx="11" ${P} ${S} stroke-width="2.6"/>
    <path d="M-7 -1 h-4 a5 5 0 0 0 0 10 h4 M7 -1 h4 a5 5 0 0 1 0 10 h-4 M-5 4 h10" fill="none" ${S} stroke-width="2" transform="translate(0,-4)"/></g>` },
  box: { upright: true, svg: `<g transform="translate(0,-14)">
    <path d="M-16 -12 h32 v26 h-32z" fill="#d9a066" ${S} stroke-width="2.6"/>
    <path d="M-16 -4 h32 M-4 -12 v8 h8 v-8" ${S} stroke-width="1.6"/></g>` },
  camera: { upright: true, svg: `<g transform="translate(-4,-22)">
    <rect x="-16" y="-20" width="32" height="22" rx="5" ${I}/>
    <rect x="-8" y="-25" width="12" height="6" rx="2" ${I}/>
    <circle cx="0" cy="-9" r="7.5" ${P} stroke="var(--ink)" stroke-width="2.5"/>
    <circle cx="0" cy="-9" r="3.5" ${I}/></g>` },
  // A sign on a stick, raised beside his head (holdSign): it used to be a board held across his
  // tiny torso, which read as a placard hung round his neck. The fist is drawn again over the stick
  // so he grips it; .sign-face is flipped back by the rig when he faces left, so the words never mirror.
  picket: { upright: true, lift: 24, svg: `
    <rect x="-2.6" y="-34" width="5.2" height="42" rx="2" fill="#d9a066" ${S} stroke-width="2.2"/>
    <circle r="5.6" class="hand"/>
    <g class="sign-face" transform="translate(0,-56)">
      <rect x="-39" y="-22" width="78" height="44" rx="6" ${P} ${S}/>
      <text class="sign-text" x="0" y="5" font-size="14" text-anchor="middle" font-weight="800" fill="var(--ink)"></text>
    </g>` },
  // the canopy clears his tallest hair spike (it used to sit low enough for the spikes to poke through)
  umbrella: { upright: true, lift: 78, behind: true, svg: `
    <path d="M0 0 L-28 -212" ${S} stroke-width="3"/>
    <path d="M0 4 q0 6 -6 5" fill="none" ${S} stroke-width="3"/>
    <g transform="translate(-28,-52)"><path d="M-84 -156 q84 -76 168 0 q-21 -12 -42 0 q-21 -12 -42 0 q-21 -12 -42 0 q-21 -12 -42 0z" ${A} ${S}/>
    <path d="M0 -194 v-8" ${S} stroke-width="3"/></g>` },
  fan: { upright: false, svg: `
    <path d="M0 0 l-14 -24 q14 -10 28 0z" ${P} ${S} stroke-width="2.6"/>
    <path d="M0 0 l-7 -26 M0 0 v-27 M0 0 l7 -26" ${S} stroke-width="1.4"/>` },
  yoyo: { upright: true, svg: `<path class="yoyo-string" d="M0 0 v18" fill="none" stroke="var(--ink)" stroke-width="1.8" stroke-linecap="round"/>
    <g class="yoyo-disc"><circle cx="0" cy="24" r="7" ${A} ${S} stroke-width="2.6"/><circle cx="0" cy="24" r="2" ${I}/></g>` },
  binoculars: { upright: true, svg: `<g transform="translate(-6,-30)">
    <rect x="-15" y="-10" width="12" height="16" rx="4" ${I}/><rect x="3" y="-10" width="12" height="16" rx="4" ${I}/>
    <rect x="-4" y="-6" width="8" height="6" ${I}/></g>` },
  // a real thumbs-up: a bare round hand at his cheek read as nothing at all
  thumb: { upright: true, svg: `<path d="M-4 -3 L-3.5 -13 q0.5 -4 3.8 -3.6 q3.2 0.5 2.7 4.6 L2.4 -5" fill="var(--skin)" stroke="var(--ink)" stroke-width="3" stroke-linejoin="round" stroke-linecap="round"/>
    <path d="M-7 -4 q0 -3 3 -3 h7 q4 0 4 4 v4 q0 6 -6 6 h-2 q-6 0 -6 -6z" fill="var(--skin)" stroke="var(--ink)" stroke-width="3" stroke-linejoin="round"/>
    <path d="M1 -2 h5 M1 2 h5" stroke="var(--ink)" stroke-width="1.6" stroke-linecap="round"/>` },
  // what he drew (doodle), held up by its bottom edge
  drawing: { upright: true, lift: 10, svg: `<g transform="translate(0,-24)">
    <rect x="-24" y="-28" width="48" height="54" rx="3" ${P} ${S} stroke-width="2.8"/>
    <path d="M-13 -4 l-1 -13 l8 6 h11 l8 -6 l-1 13 q0 13 -12.500 13 q-12.500 0 -12.500 -13z" fill="var(--accent)" ${S} stroke-width="2.2"/>
    <path d="M-6 -4 v2 M5 -4 v2 M-3 3 q1.500 2 2.500 0 q1 2 2.500 0 M-19 -1 l7 1 M-19 5 l7 -2 M18 -1 l-7 1 M18 5 l-7 -2" fill="none" ${S} stroke-width="1.8"/>
    <path d="M-12 17 h10 M4 17 h7" ${S} stroke-width="1.6" opacity=".5"/></g>` },
  ball: { upright: true, svg: `<circle cx="0" cy="-4" r="6" ${A} ${S} stroke-width="2.4"/>` },
  // desk.ts: things he grabs off your desktop
  usb: { upright: true, svg: `<g transform="translate(0,-10)">
    <rect x="-7" y="-14" width="14" height="22" rx="3" fill="#3e63dd" ${S} stroke-width="2.4"/>
    <rect x="-5" y="-24" width="10" height="10" ${P} ${S} stroke-width="2.2"/>
    <path d="M-2 -21 h1 M2 -21 h1" ${S} stroke-width="1.8"/></g>` },
  pic: { upright: true, svg: `<g transform="translate(0,-16)">
    <rect x="-18" y="-14" width="36" height="28" rx="2" ${P} ${S} stroke-width="2.6"/>
    <path d="M-13 9 l9 -10 l6 6 l5 -5 l7 9z" fill="#46a758" ${S} stroke-width="1.6"/>
    <circle cx="9" cy="-6" r="3.5" fill="#f4c542"/></g>` },
  stack: { upright: true, svg: `<g transform="translate(0,-14)">
    <path d="M-10 -20 h18 l5 5 v22 h-23z" ${P} ${S} stroke-width="2.2" transform="rotate(-10)"/>
    <path d="M-12 -18 h18 l5 5 v22 h-23z" ${P} ${S} stroke-width="2.2" transform="rotate(6)"/>
    <path d="M-12 -16 h20 l6 6 v24 h-26z" ${P} ${S} stroke-width="2.6"/>
    <path d="M-7 -6 h14 M-7 0 h14 M-7 6 h9" ${S} stroke-width="1.4"/></g>` },
  broom: { upright: false, svg: `<path d="M0 30 L0 -30" ${S} stroke-width="7.5"/><path d="M0 30 L0 -30" stroke="#b07a45" stroke-width="4" stroke-linecap="round"/>
    <path d="M-9 -30 h18 l5 -16 h-28z" fill="#f4c542" ${S} stroke-width="2.4"/>
    <path d="M-7 -35 l-2 -8 M-2 -35 l-1 -9 M3 -35 l1 -9 M8 -35 l2 -8" ${S} stroke-width="1.3"/>` },
  phone: { upright: true, svg: `<rect x="-7" y="-22" width="14" height="24" rx="3" ${I}/>
    <rect x="-5" y="-19" width="10" height="16" rx="1.5" fill="var(--accent)" opacity=".85"/>` },
  plug: { upright: true, svg: `
    <rect x="-6" y="-14" width="12" height="14" rx="2" ${P} ${S} stroke-width="2.6"/>
    <path d="M-3 -14 v-7 M3 -14 v-7" ${S} stroke-width="2.4"/>
    <path d="M0 0 q0 30 -30 34" fill="none" ${S} stroke-width="2.4"/>` },
  // Claude Code at work (anims/claude.ts): tools along the forearm point away from the elbow (−y)
  hammer: { upright: false, svg: `<path d="M0 6 L0 -30" stroke="#b07a45" stroke-width="6" stroke-linecap="round"/>
    <path d="M0 6 L0 -30" fill="none" ${S} stroke-width="1.6" opacity=".55"/>
    <path d="M-15 -40 h22 q8 0 8 5 v1 q0 5 -8 5 h-22z" fill="#8a929c" ${S} stroke-width="2.6"/>` },
  wrench: { upright: false, svg: `<path d="M0 6 L0 -22" stroke="#8a929c" stroke-width="7" stroke-linecap="round"/>
    <path d="M-9 -24 q-3 -12 5 -17 l1 9 h6 l1 -9 q8 5 5 17 q-9 6 -18 0z" fill="#8a929c" ${S} stroke-width="2.4"/>` },
  magnifier: { upright: false, svg: `<path d="M0 6 L0 -14" ${S} stroke-width="5"/>
    <circle cx="0" cy="-26" r="12" fill="#cfe6f5" fill-opacity=".55" ${S}/>
    <path d="M-6 -31 q3 -4 8 -4" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" opacity=".9"/>` },
  flask: { upright: true, svg: `<g transform="translate(0,-4)">
    <path d="M-5 -34 v12 l-11 20 q-2 6 5 6 h22 q7 0 5 -6 l-11 -20 v-12z" ${P} ${S} stroke-width="2.6"/>
    <path d="M-12 -8 h24 l3 6 q1 4 -4 4 h-22 q-5 0 -4 -4z" fill="#46a758" opacity=".85"/>
    <path d="M-8 -34 h16" ${S} stroke-width="2.6"/>
    <circle cx="-2" cy="-12" r="2" fill="#46a758"/><circle cx="3" cy="-17" r="1.4" fill="#46a758"/></g>` },
  terminal: { upright: true, svg: `<g transform="translate(0,-14)">
    <rect x="-20" y="-15" width="40" height="27" rx="4" ${I}/>
    <rect x="-17" y="-12" width="34" height="21" rx="2" fill="#1d2330"/>
    <path d="M-12 -6 l5 4 -5 4 M-4 4 h8" fill="none" stroke="#46a758" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></g>` },
  wand: { upright: false, svg: `<path d="M0 0 l0 -26" ${S} stroke-width="3"/>
    <path d="M0 -34 l2.5 5 5.5 .8 -4 3.8 1 5.4 -5 -2.6 -5 2.6 1 -5.4 -4 -3.8 5.5 -.8z" ${A} ${S} stroke-width="1.6"/>` },
};

/** Things that sit on the head (head local coords; face centre = 0,0). */
export const HATS: Record<string, string> = {
  headphones: `
    <path d="M-72 4 q-6 -96 72 -100 q78 4 72 100" fill="none" stroke="var(--paper)" stroke-width="13" stroke-linecap="round"/>
    <path d="M-72 4 q-6 -96 72 -100 q78 4 72 100" fill="none" stroke="var(--ink)" stroke-width="7" stroke-linecap="round"/>
    <rect x="-82" y="-8" width="18" height="30" rx="8" ${A} ${S}/>
    <rect x="64" y="-8" width="18" height="30" rx="8" ${A} ${S}/>`,
  cap: `
    <path d="M-60 -70 q60 -70 120 0 z" ${A} ${S}/>
    <path d="M30 -72 q40 -6 62 8 q-28 6 -62 4z" ${A} ${S}/>
    <circle cx="0" cy="-104" r="4" ${I}/>`,
  party: `
    <path d="M-22 -96 L4 -170 L30 -96 z" ${A} ${S}/>
    <path d="M-12 -122 l30 -6 M-4 -146 l18 -4" stroke="var(--paper)" stroke-width="4" stroke-linecap="round"/>
    <circle cx="4" cy="-172" r="6" fill="var(--paper)" ${S} stroke-width="2.4"/>`,
  nightcap: `
    <path d="M-62 -78 q20 -60 80 -50 q40 10 48 70 q8 30 -6 42 q-10 -40 -22 -52 q-50 -20 -100 -10z" ${A} ${S}/>
    <path d="M-66 -76 q66 -24 132 0" fill="none" stroke="var(--paper)" stroke-width="9" stroke-linecap="round"/>
    <circle cx="58" cy="-2" r="9" fill="var(--paper)" ${S} stroke-width="2.6"/>`,
  crown: `<path d="M-30 -104 l8 -30 l14 18 l8 -26 l8 26 l14 -18 l8 30z" fill="#f4c542" ${S}/>`,
  sunglasses: `
    <path d="M-56 -14 h50 q2 30 -24 30 q-26 0 -26 -30z M6 -14 h50 q0 30 -26 30 q-26 0 -24 -30z" ${I}/>
    <path d="M-6 -12 h12" stroke="var(--ink)" stroke-width="5"/>
    <path d="M-48 -8 l10 0 M14 -8 l10 0" stroke="#fff" stroke-width="2.5" stroke-linecap="round" opacity=".7"/>`,
};

// Things held up to his eyes: drawn on the face, over both lenses, so they turn with his head. His hands
// come up beside them (eyesUp in anims/util.ts). In a hand they only ever covered one eye.
HATS.binoculars = `
    <path d="M-10 -8 h20 v16 h-20z" ${I}/>
    <path d="M-46 -20 q0 -6 6 -6 h24 q6 0 6 6 v40 q0 8 -8 8 h-20 q-8 0 -8 -8z M10 -20 q0 -6 6 -6 h24 q6 0 6 6 v40 q0 8 -8 8 h-20 q-8 0 -8 -8z" ${I} stroke="var(--paper)" stroke-width="2.6"/>
    <circle cx="-28" cy="5" r="13" fill="#cfe6f5" stroke="var(--paper)" stroke-width="2.4"/><circle cx="28" cy="5" r="13" fill="#cfe6f5" stroke="var(--paper)" stroke-width="2.4"/>
    <path d="M-35 3 q2 -7 8 -7 M21 3 q2 -7 8 -7" fill="none" stroke="#fff" stroke-width="3.2" stroke-linecap="round"/>`;
HATS.camera = `
    <rect x="-20" y="-34" width="28" height="12" rx="3" ${I} stroke="var(--paper)" stroke-width="2.4"/>
    <rect x="-46" y="-25" width="92" height="52" rx="8" ${I} stroke="var(--paper)" stroke-width="2.6"/>
    <circle cx="0" cy="1" r="19" ${P} stroke="var(--ink)" stroke-width="2"/><circle cx="0" cy="1" r="13" ${I}/>
    <path d="M-7 -2 q2 -7 8 -7" fill="none" stroke="#fff" stroke-width="3" stroke-linecap="round"/>
    <rect x="25" y="-18" width="13" height="8" rx="2" fill="#ffd84a"/>`;
HATS.magnifier = `
    <path d="M39 25 L48 60" ${S} stroke-width="8"/><path d="M40 28 L48 60" stroke="#b07a45" stroke-width="3.6" stroke-linecap="round"/>
    <circle cx="28" cy="4" r="27" ${P} stroke="var(--ink)" stroke-width="5.500"/>
    <ellipse cx="28" cy="4" rx="21" ry="18" fill="#fff" stroke="var(--ink)" stroke-width="2.6"/>
    <g class="mag-eye"><circle cx="28" cy="4" r="10.500" fill="#1a1a1a"/><circle cx="24" cy="0" r="3.2" fill="#fff"/></g>
    <path d="M10 -8 q4 -9 13 -11" fill="none" stroke="#9cc9ee" stroke-width="3.4" stroke-linecap="round"/>`;

/** Scene props that live in the root (body) space, not in a hand. */
export const SCENE: Record<string, string> = {
  // twin tanks strapped on behind him (he faces you, so they peek out either side of his shirt)
  jetpack: `
    <g>
      <rect x="-40" y="-40" width="15" height="36" rx="7" fill="#b9c2cc" stroke="var(--ink)" stroke-width="3"/>
      <rect x="25" y="-40" width="15" height="36" rx="7" fill="#b9c2cc" stroke="var(--ink)" stroke-width="3"/>
      <path d="M-38 -4 l-3 9 h17 l-3 -9z M27 -4 l-3 9 h17 l-3 -9z" fill="var(--ink)"/>
      <path d="M-36 -32 v14 M29 -32 v14" stroke="#fff" stroke-width="3" stroke-linecap="round" opacity=".6"/>
      <rect x="-40" y="-26" width="15" height="5" fill="#e5484d"/><rect x="25" y="-26" width="15" height="5" fill="#e5484d"/>
    </g>`,
  laptop: `
    <g transform="translate(0,-6)">
      <path d="M-30 -2 l5 -32 h50 l5 32z" fill="#cfd5dc" stroke="var(--ink)" stroke-width="3.2" stroke-linejoin="round"/>
      <path d="M-3 -21 q3 -5 6 0 q-3 5 -6 0z" fill="var(--ink)" opacity=".6"/>
      <rect x="-36" y="-3" width="72" height="6" rx="2" fill="var(--paper)" stroke="var(--ink)" stroke-width="3"/>
    </g>`,
  box: `
    <rect x="-30" y="-52" width="60" height="44" rx="3" fill="#d8b07a" stroke="var(--ink)" stroke-width="3.2"/>
    <path d="M-30 -40 h60 M0 -52 v12" stroke="var(--ink)" stroke-width="2.4"/>
    <text class="box-label" x="0" y="-18" font-size="13" text-anchor="middle" font-weight="800" fill="var(--ink)">RAM</text>`,
  scarf: `
    <path d="M-22 -2 q22 12 44 0 l0 9 q-22 12 -44 0z" fill="var(--accent)" stroke="var(--ink)" stroke-width="3"/>
    <path d="M10 6 l4 24 l10 -2 l-4 -22z" fill="var(--accent)" stroke="var(--ink)" stroke-width="3"/>`,
};
