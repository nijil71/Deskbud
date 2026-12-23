// The light around him while he's listening: a ribbon of colour that hugs his real outline (hair
// spikes, arms, legs, whatever he's holding), flows round him and moves with your voice.
//
// Each frame his outline is filled into a small mask, the GPU turns that into "how far is the nearest
// bit of him" (jump flooding, then a blur so the light rounds off corners), and one shader paints the
// light from that distance. It's behind him, so it can never cover his face. It belongs to him, not to
// an action: whatever he does, or if you pick him up, it stays on until hide().
//
// Costs nothing when it's off: no frame work, and the canvas isn't displayed.
import type { Buddy } from "./buddy";
import { CX, GROUND, H, W } from "./rig";
import { Spring, clamp } from "./pose";

export type VoiceState = "listen" | "think" | "do" | "done" | "huh" | "bye";
export interface VoiceNow {
  state: VoiceState;
  /** how loud you are right now, 0..1 (measured against the room) */
  level: number;
}

const MASK = 0.75;                 // mask px per drawing px
const FW = 140, FH = 200;          // the distance field: half his box
const JUMPS = [64, 32, 16, 8, 4, 2, 1];
const FADE = 0.35;                 // s to go out
const PULSE = 0.75, WOBBLE = 0.6;  // s: the "done" ring, the "didn't get that" shake

/** What the light does in each state: how wide (px), how fast the colours travel (turns/s), how much
 *  of it gathers into one running comet, and how colourful it is. */
const LOOK: Record<VoiceState, { wide: number; flow: number; comet: number; sat: number }> = {
  listen: { wide: 11, flow: 0.13, comet: 0, sat: 1 },
  think: { wide: 8, flow: 0.2, comet: 1, sat: 1 },
  do: { wide: 11, flow: 0.42, comet: 0.25, sat: 1 },
  done: { wide: 12, flow: 0.2, comet: 0, sat: 1 },
  huh: { wide: 7, flow: 0.05, comet: 0, sat: 0.35 },
  bye: { wide: 8, flow: 0.13, comet: 0, sat: 1 },
};

const VERT = `#version 300 es
void main() { gl_Position = vec4(gl_VertexID == 1 ? 3. : -1., gl_VertexID == 2 ? 3. : -1., 0., 1.); }`;

// the field passes work in texels of the field; row 0 is the top of his box in all of them
const SEED = `#version 300 es
precision highp float; uniform sampler2D tex; out vec4 o;
void main() { float m = texture(tex, gl_FragCoord.xy / vec2(${FW}., ${FH}.)).a; o = vec4(m > .45 ? gl_FragCoord.xy : vec2(-999.), 0., 1.); }`;
const JUMP = `#version 300 es
precision highp float; uniform sampler2D tex; uniform float hop; out vec4 o;
void main() {
  vec2 p = gl_FragCoord.xy, best = vec2(-999.); float bd = 1e9;
  for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
    ivec2 q = ivec2(p) + ivec2(x, y) * int(hop);
    if (q.x < 0 || q.y < 0 || q.x >= ${FW} || q.y >= ${FH}) continue;
    vec2 s = texelFetch(tex, q, 0).xy;
    float d = dot(s - p, s - p);
    if (s.x > 0. && d < bd) { bd = d; best = s; }
  }
  o = vec4(best, 0., 1.);
}`;
const DIST = `#version 300 es
precision highp float; uniform sampler2D tex; out vec4 o;
void main() { vec2 s = texelFetch(tex, ivec2(gl_FragCoord.xy), 0).xy; o = vec4(s.x < 0. ? 200. : distance(s, gl_FragCoord.xy) * 2., 0., 0., 1.); }`;
const BLUR = `#version 300 es
precision highp float; uniform sampler2D tex; uniform vec2 dir; out vec4 o;
void main() {
  vec2 px = 1. / vec2(${FW}., ${FH}.), p = gl_FragCoord.xy; float a = 0., w = 0.;
  for (float i = -5.; i <= 5.; i++) { float k = exp(-i * i / 9.); a += k * texture(tex, (p + dir * i) * px).r; w += k; }
  o = vec4(a / w, 0., 0., 1.);
}`;

const LIGHT = `#version 300 es
precision highp float;
uniform sampler2D field; uniform vec2 res, mid;
uniform float flow, t, wide, level, comet, orbit, sat, pulse, show, reveal, shake, quiet;
out vec4 o;

float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p); f = f * f * f * (f * (f * 6. - 15.) + 10.);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}
// blue, cyan, violet, magenta, pink, orange, gold and round again: each next to one it mixes well with
vec3 hue(float h) {
  const vec3 c[8] = vec3[8](vec3(.04, .42, 1.), vec3(.02, .78, 1.), vec3(.30, .40, 1.), vec3(.60, .22, 1.), vec3(.96, .16, .86), vec3(1., .20, .50), vec3(1., .46, .16), vec3(1., .72, .16));
  h = fract(h) * 8.; int i = int(h);
  if (i == 7) { // gold home to blue by way of pink and violet: straight there is grey
    float f = h - 7.;
    return f < .5 ? mix(c[7], vec3(1., .30, .62), smoothstep(0., 1., f * 2.)) : mix(vec3(1., .30, .62), c[0], smoothstep(0., 1., f * 2. - 1.));
  }
  return mix(c[i], c[i + 1], smoothstep(0., 1., h - float(i)));
}

void main() {
  vec2 p = vec2(gl_FragCoord.x, res.y - gl_FragCoord.y) / res * vec2(${W}., ${H}.);
  p.x += shake;
  vec2 q = p - mid;
  float far = length(q), ang = atan(q.y * .8, q.x) / 6.2831853;
  vec2 ring = vec2(cos(ang * 6.2831853), sin(ang * 6.2831853)); // noise on a circle: no seam behind him
  float d = max(0., texture(field, p / vec2(${W}., ${H}.)).r - 2.2);
  // his window can end at his box: the nearer its edge, the faster the light falls off, so it
  // rounds off inside instead of being cut straight
  vec2 e = min(p, vec2(${W}., ${H}.) - p);
  float real = d;
  d /= max(.02, smoothstep(-4., 62., e.x) * smoothstep(-4., 46., e.y));

  // the ribbon's edge is never still: slow swells, and with your voice, quick ripples along it
  float swell = noise(ring * 1.5 + vec2(t * .32, -t * .24) + 7.) * .65 + noise(p * .022 + vec2(-t * .4, t * .3)) * .35;
  float ripple = noise(ring * 4.5 + vec2(t * 2.1, t * -1.7) + 30.);
  float w = wide * (.55 + .95 * swell) + level * (5. + 17. * ripple);

  // a comet with a tail, running round him
  float behind = fract(orbit - ang), head = exp(-behind * 4.2) + exp(-(1. - behind) * 26.);
  float lit = mix(1., .42 + 1.0 * head, comet);
  w *= mix(1., .55 + 1.5 * head, comet);

  float ribbon = exp(-pow(d / (w * 1.2), 2.1));
  float bloom = exp(-d / (9. + w * .75)) * (.42 + .2 * level);
  float core = exp(-d * d / 7.);
  float a = (ribbon * .88 + bloom * (1. - ribbon)) * lit * (.82 + .36 * swell);

  // the ring that leaves when something's done
  float r = pulse * 50., ringA = pulse > 0. ? exp(-pow((d - r) / (3.5 + pulse * 6.), 2.)) * pow(1. - pulse, 1.2) : 0.;
  a = max(a, ringA * .95);

  vec3 c = hue(ang * 1. - flow + swell * .2 - min(real, 40.) * .0045);
  float hot = core * (.34 + .16 * level) + comet * exp(-behind * 11.) * core * .4 + ringA * .25;
  c = mix(c, vec3(1.), clamp(hot, 0., .72));
  c = mix(mix(vec3(dot(c, vec3(.3, .5, .2))), vec3(.80, .78, .92), .6), c, sat);

  // called: it opens out from his middle
  a *= smoothstep(reveal * 300., reveal * 300. - 70., far);
  a *= smoothstep(0., 12., min(e.x, e.y)) * show * mix(1., .72, quiet);
  a = clamp(a, 0., 1.);
  a += (hash(gl_FragCoord.xy + fract(t)) - .5) / 255. * step(.004, a); // no bands in the soft part
  o = vec4(c * a, a);
}`;

interface Gpu {
  gl: WebGL2RenderingContext;
  seed: Prog; jump: Prog; dist: Prog; blur: Prog; light: Prog;
  mask: WebGLTexture;
  a: Target; b: Target;
}
interface Prog { p: WebGLProgram; u: (name: string) => WebGLUniformLocation | null }
interface Target { tex: WebGLTexture; fb: WebGLFramebuffer }

export class Aura {
  private get: (() => VoiceNow) | null = null;
  private calm = false;
  private leaving = 0;              // s since hide(); 0 = not leaving
  private canvas: HTMLCanvasElement;
  private mask = document.createElement("canvas");
  private ink: CanvasRenderingContext2D;
  private gpu: Gpu | null = null;
  private plain: HTMLDivElement | null = null; // without WebGL: a blurred ring of the same colours
  // the light's own motion, on top of the state
  private state: VoiceState = "listen";
  private since = 0;                // s in this state
  private t = 0;
  private flow = 0;
  private orbit = 0;
  private level = 0;
  private pulse = -1;
  private wobble = -1;
  private open = new Spring(0, 190, 17);    // coming on, with a little overshoot
  private wide = new Spring(0, 90, 15);
  private speed = new Spring(0.13, 40, 13);
  private comet = new Spring(0, 60, 15.5);
  private sat = new Spring(1, 70, 16.7);

  constructor(private b: Buddy) {
    const c = this.canvas = document.createElement("canvas");
    c.style.cssText = `position:absolute;left:0;top:0;width:${W}px;height:${H}px;pointer-events:none;display:none`;
    b.rig.svg.before(c);
    this.mask.width = W * MASK; this.mask.height = H * MASK;
    this.ink = this.mask.getContext("2d")!;
    c.addEventListener("webglcontextlost", (e) => { e.preventDefault(); this.gpu = null; });
    c.addEventListener("webglcontextrestored", () => { this.gpu = this.setup(); });
    // the first draw compiles the shaders (~0.2 s): get that over with now, not when he's called
    requestIdleCallback(() => { if (!this.gpu && !b.glow && (this.gpu = this.setup())) this.paint({ wide: 1 }); }, { timeout: 4000 });
  }

  get on() { return !!this.get; }

  show(get: () => VoiceNow, calm = false) {
    const fresh = !this.b.glow;
    this.get = get; this.calm = calm; this.leaving = 0;
    if (fresh) {
      this.state = get().state;
      this.level = 0; this.pulse = this.wobble = -1;
      this.open.x = this.open.v = 0; this.wide.x = this.wide.v = 0;
      this.comet.x = this.comet.v = 0; this.sat.x = 1; this.sat.v = 0;
      this.gpu ??= this.setup();
      if (this.gpu) this.canvas.style.display = "";
      else this.plainRing();
      this.b.glow = this.frame;
    }
    this.b.wake();
  }

  hide() {
    if (!this.get) return;
    this.get = null;
    this.leaving = 1e-6;
    if (this.b.hidden) this.off(); // no frames while he's hidden: nothing to fade
  }

  private off() {
    this.b.glow = undefined;
    this.leaving = 0;
    this.canvas.style.display = "none";
    this.plain?.remove(); this.plain = null;
  }

  /** Once per drawn frame (buddy.ts), after he's been posed. */
  private frame = (dt: number) => {
    const now = this.get?.();
    if (now && now.state !== this.state) {
      this.state = now.state; this.since = 0;
      if (now.state === "done") this.pulse = 0;
      if (now.state === "huh") this.wobble = 0;
    }
    if (this.leaving) { this.leaving += dt; if (this.leaving >= FADE) return this.off(); }
    this.since += dt;
    // "done" and "huh" are moments: after them he's listening again, whether or not he's been told
    const look = LOOK[(this.state === "done" || this.state === "huh") && this.since > 0.8 ? "listen" : this.state], calm = this.calm;
    const want = now && this.state === "listen" ? clamp(now.level, 0, 1) : 0;
    this.level += (want - this.level) * (1 - Math.exp(-dt * (want > this.level ? 26 : 6.5))); // quick to rise, slow to fall
    const open = this.open.step(1, dt), wide = this.wide.step(look.wide, dt);
    const speed = this.speed.step(look.flow, dt), comet = this.comet.step(calm ? 0 : look.comet, dt), sat = this.sat.step(look.sat, dt);
    const pace = calm ? 0.25 : 1;
    this.t += dt * pace * (1 + this.level * 1.4);
    this.flow = (this.flow + dt * pace * (speed + this.level * 0.28)) % 1;
    this.orbit = (this.orbit + dt * 0.95) % 1;
    if (this.pulse >= 0 && (this.pulse += dt / PULSE) >= 1) this.pulse = -1;
    if (this.wobble >= 0 && (this.wobble += dt / WOBBLE) >= 1) this.wobble = -1;

    const out = this.leaving ? (1 - this.leaving / FADE) ** 1.6 : 1;
    const wob = this.wobble >= 0 && !calm ? Math.sin(this.wobble * Math.PI * 5) * 7 * (1 - this.wobble) ** 1.2 : 0;
    const ring = this.pulse >= 0 && !calm ? 1 - (1 - this.pulse) ** 2.2 : 0;
    const level = calm ? this.level * 0.25 : this.level;
    if (this.plain) {
      this.plain.style.opacity = String(out * Math.min(1, open) * 0.9);
      this.plain.style.transform = `translate(${this.b.pose.x + wob}px,${this.b.pose.y}px) scale(${open * (1 + level * 0.12 + ring * 0.1)})`;
      (this.plain.firstElementChild as HTMLElement).style.transform = `rotate(${this.flow * 360}deg)`;
      return;
    }
    this.paint({ flow: this.flow, t: this.t % 1000, wide: Math.max(0.5, wide * open), level, comet: clamp(comet, 0, 1), orbit: this.orbit, sat: clamp(sat, 0, 1), pulse: ring, show: out * Math.min(1, open * 1.6), reveal: open, shake: wob, quiet: calm ? 1 : 0 });
  };

  /** One picture of the light: his outline, the distance from it, the light. */
  private paint(light: Record<string, number>) {
    const g = this.gpu;
    if (!g || g.gl.isContextLost()) return;
    const gl = g.gl;
    this.trace();

    gl.disable(gl.BLEND);
    gl.bindTexture(gl.TEXTURE_2D, g.mask);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, this.mask);
    gl.viewport(0, 0, FW, FH);
    let from = g.b, to = g.a;
    const pass = (prog: Prog, tex: WebGLTexture) => {
      gl.useProgram(prog.p);
      gl.bindFramebuffer(gl.FRAMEBUFFER, to.fb);
      gl.bindTexture(gl.TEXTURE_2D, tex);
    };
    const draw = () => { gl.drawArrays(gl.TRIANGLES, 0, 3); [from, to] = [to, from]; };
    pass(g.seed, g.mask); draw();
    for (const j of JUMPS) { pass(g.jump, from.tex); gl.uniform1f(g.jump.u("hop"), j); draw(); }
    pass(g.dist, from.tex); draw();
    pass(g.blur, from.tex); gl.uniform2f(g.blur.u("dir"), 1, 0); draw();
    pass(g.blur, from.tex); gl.uniform2f(g.blur.u("dir"), 0, 1); draw();

    const r = clamp(this.b.world.scale, 0.75, 2), cw = Math.round(W * r), ch = Math.round(H * r);
    if (this.canvas.width !== cw || this.canvas.height !== ch) { this.canvas.width = cw; this.canvas.height = ch; }
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, cw, ch);
    const L = g.light;
    gl.useProgram(L.p);
    gl.bindTexture(gl.TEXTURE_2D, from.tex);
    const p = this.b.pose;
    gl.uniform2f(L.u("res"), cw, ch);
    gl.uniform2f(L.u("mid"), CX + p.x, GROUND - 112 + p.y);
    for (const [k, v] of Object.entries(light))
      gl.uniform1f(L.u(k), v);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  /** His outline, filled in: the mask. */
  private trace() {
    const c = this.ink;
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.clearRect(0, 0, this.mask.width, this.mask.height);
    c.lineCap = c.lineJoin = "round";
    for (const { el, line } of this.b.rig.outline()) {
      const m = el.getCTM();
      if (!m) continue;
      c.setTransform(m.a * MASK, m.b * MASK, m.c * MASK, m.d * MASK, m.e * MASK, m.f * MASK);
      const n = (a: string) => +(el.getAttribute(a) ?? 0);
      let path: Path2D;
      if (el.tagName === "path") path = new Path2D(el.getAttribute("d") ?? "");
      else {
        path = new Path2D();
        if (el.tagName === "rect") path.rect(n("x"), n("y"), n("width"), n("height"));
        else if (el.tagName === "line") { path.moveTo(n("x1"), n("y1")); path.lineTo(n("x2"), n("y2")); }
        else { const r = n("r"); path.ellipse(n("cx"), n("cy"), n("rx") || r, n("ry") || r, 0, 0, Math.PI * 2); }
      }
      c.lineWidth = line || 4;
      c.stroke(path);
      if (!line) c.fill(path);
    }
  }

  private setup(): Gpu | null {
    const gl = this.canvas.getContext("webgl2", { alpha: true, premultipliedAlpha: true, antialias: false, depth: false, stencil: false, powerPreference: "low-power" });
    if (!gl || gl.isContextLost() || !(gl.getExtension("EXT_color_buffer_float") ?? gl.getExtension("EXT_color_buffer_half_float"))) return null;
    const shader = (type: number, src: string) => { const s = gl.createShader(type)!; gl.shaderSource(s, src); gl.compileShader(s); return s; };
    const prog = (src: string): Prog => {
      const p = gl.createProgram()!, f = shader(gl.FRAGMENT_SHADER, src);
      gl.attachShader(p, shader(gl.VERTEX_SHADER, VERT)); gl.attachShader(p, f); gl.linkProgram(p);
      if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getShaderInfoLog(f) || gl.getProgramInfoLog(p) || "shader");
      const at = new Map<string, WebGLUniformLocation | null>();
      return { p, u: (n) => { if (!at.has(n)) at.set(n, gl.getUniformLocation(p, n)); return at.get(n)!; } };
    };
    const texture = () => {
      const t = gl.createTexture()!;
      gl.bindTexture(gl.TEXTURE_2D, t);
      for (const k of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, k, gl.LINEAR);
      for (const k of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, k, gl.CLAMP_TO_EDGE);
      return t;
    };
    const target = (): Target => {
      const tex = texture(), fb = gl.createFramebuffer()!;
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA16F, FW, FH, 0, gl.RGBA, gl.HALF_FLOAT, null);
      gl.bindFramebuffer(gl.FRAMEBUFFER, fb);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
      return { tex, fb };
    };
    try {
      gl.bindVertexArray(gl.createVertexArray());
      return { gl, seed: prog(SEED), jump: prog(JUMP), dist: prog(DIST), blur: prog(BLUR), light: prog(LIGHT), mask: texture(), a: target(), b: target() };
    } catch (e) { console.warn("aura:", e); return null; }
  }

  private plainRing() {
    const d = this.plain = document.createElement("div");
    d.style.cssText = `position:absolute;left:${CX - 100}px;top:${GROUND - 250}px;width:200px;height:262px;border-radius:50%;overflow:hidden;pointer-events:none;`
      + "-webkit-mask:radial-gradient(closest-side,#000 60%,transparent)";
    d.innerHTML = `<div style="position:absolute;inset:-40px;background:conic-gradient(#0a6bff,#05c7ff,#4d66ff,#9938ff,#f529db,#ff3380,#ff7529,#ffb829,#ff4d9e,#0a6bff)"></div>`;
    this.b.rig.svg.before(d);
  }
}
