// The outline round him while he's listening: his speech bubble's own look (paper, an ink line, a thin
// light edge) wrapped round his real shape (hair spikes, arms, legs, whatever he's holding). It grows out
// of him when he's called and goes back in when he's not; short strokes outside it are your voice.
//
// Each frame his shape is filled into a small mask, the GPU turns that into "how far is the nearest bit
// of him" (jump flooding, then a blur so the line rounds off corners), and one shader draws the line from
// that distance. It's behind him, so it can never cover his face. It belongs to him, not to an action:
// whatever he does, or if you pick him up, it stays on until hide().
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
const FADE = 0.22;                 // s to go back in
const PULSE = 0.75, WOBBLE = 0.6;  // s: the "done" ring, the "didn't get that" shake

/** The line in each state: how far out it sits (px), in how many strokes it's drawn, how much of each is
 *  left open, and how fast the strokes run round him (turns/s). */
const LOOK: Record<VoiceState, { out: number; strokes: number; gap: number; run: number }> = {
  listen: { out: 8, strokes: 1, gap: 0, run: 0.95 },
  think: { out: 8, strokes: 1, gap: 0.5, run: 0.95 },  // one stroke, forever being drawn
  do: { out: 8, strokes: 3, gap: 0.3, run: 0.8 },      // three, busy
  done: { out: 9, strokes: 1, gap: 0, run: 0.95 },
  huh: { out: 8, strokes: 22, gap: 0.45, run: 0 },     // it's come apart
  bye: { out: 8, strokes: 1, gap: 0, run: 0.95 },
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

const LINE = `#version 300 es
precision highp float;
uniform sampler2D field; uniform vec2 res, mid;
uniform float t, far, level, strokes, gap, orbit, pulse, show, shake, quiet;
out vec4 o;
const vec3 INK = vec3(.086, .075, .075), PAPER = vec3(1.);

float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}
// an ink line with its light edge, laid over what's there; off = px from its middle
void draw(inout vec3 c, inout float a, float off, float on) {
  float edge = (1. - smoothstep(2.9, 3.9, off)) * on;
  c = mix(c, mix(PAPER, INK, 1. - smoothstep(1.3, 2.1, off)), edge);
  a = max(a, edge);
}

void main() {
  vec2 p = vec2(gl_FragCoord.x, res.y - gl_FragCoord.y) / res * vec2(${W}., ${H}.);
  p.x += shake;
  vec2 q = p - mid;
  float ang = atan(q.y * .8, q.x) / 6.2831853;
  vec2 ring = vec2(cos(ang * 6.2831853), sin(ang * 6.2831853)); // noise on a circle: no seam behind him
  float d = max(0., texture(field, p / vec2(${W}., ${H}.)).r - 2.2);
  // his window can end at his box: the nearer its edge, the closer to him everything is drawn
  vec2 e = min(p, vec2(${W}., ${H}.) - p);
  float near = max(.3, smoothstep(-4., 40., e.x) * smoothstep(-4., 30., e.y)), room = smoothstep(4., 14., min(e.x, e.y));

  float beat = floor(t * 7.); // drawn by hand: a new drawing every few frames, not a slow wobble
  d += (noise(ring * 3. + beat * 3.1) - .5) * 1.8 * (1. - .7 * quiet);
  float at = far * near;

  float a = 1. - smoothstep(at + 2.9, at + 3.9, d);
  float cut = (abs(fract((orbit - ang) * strokes) - .5) - .5 + gap * .5) / strokes * 600.; // px past a stroke's end
  vec3 c = mix(PAPER, INK, (1. - smoothstep(1.4, 2.2, abs(d - at))) * (1. - smoothstep(0., 1.5, cut)));

  // your voice: short strokes outside it, more and longer ones the louder you are
  for (float i = 0.; i < 2.; i++) {
    float turn = ang * (13. + i * 3.) + i * .5, id = mod(floor(turn), 13. + i * 3.);
    float len = .34 * smoothstep(.08 + i * .28, .5 + i * .3, level * (.55 + .8 * hash(vec2(id + 20., beat + i * 7.))));
    float along = max(0., abs(fract(turn) - .5) - len) * 46.;
    draw(c, a, length(vec2(along, d - at - (10. + i * 9. + level * 3.) * near)), step(.04, len) * room * step(p.y, ${GROUND - 20}.));
  }

  // done: one line leaves
  if (pulse > 0.) {
    float to = at + pulse * 26. * near;
    draw(c, a, abs(d - to), (1. - smoothstep(.6, 1., pulse)) * room * step(at + 2.2, d));
  }

  a = clamp(a * smoothstep(0., 2., min(e.x, e.y)) * show, 0., 1.);
  o = vec4(c * a, a);
}`;

interface Gpu {
  gl: WebGL2RenderingContext;
  seed: Prog; jump: Prog; dist: Prog; blur: Prog; line: Prog;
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
  private plain: HTMLDivElement | null = null; // without WebGL: a plain drawn oval
  // the line's own motion, on top of the state
  private state: VoiceState = "listen";
  private since = 0;                // s in this state
  private t = 0;
  private orbit = 0;
  private level = 0;
  private pulse = -1;
  private wobble = -1;
  private strokes = 1;
  private far = new Spring(0, 260, 19);     // how far out: comes on with a little overshoot
  private gap = new Spring(0, 160, 24);

  constructor(private b: Buddy) {
    const c = this.canvas = document.createElement("canvas");
    c.style.cssText = `position:absolute;left:0;top:0;width:${W}px;height:${H}px;pointer-events:none;display:none`;
    b.rig.svg.before(c);
    this.mask.width = W * MASK; this.mask.height = H * MASK;
    this.ink = this.mask.getContext("2d")!;
    c.addEventListener("webglcontextlost", (e) => { e.preventDefault(); this.gpu = null; });
    c.addEventListener("webglcontextrestored", () => { this.gpu = this.setup(); });
    // the first draw compiles the shaders (~0.2 s): get that over with now, not when he's called
    requestIdleCallback(() => { if (!this.gpu && !b.glow && (this.gpu = this.setup())) this.paint({ far: 1, strokes: 1 }); }, { timeout: 4000 });
  }

  get on() { return !!this.get; }

  show(get: () => VoiceNow, calm = false) {
    const fresh = !this.b.glow;
    this.get = get; this.calm = calm; this.leaving = 0;
    if (fresh) {
      this.state = get().state;
      this.level = 0; this.pulse = this.wobble = -1;
      this.far.x = this.far.v = 0; this.gap.x = this.gap.v = 0; this.strokes = 1;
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
    const far = this.far.step(look.out + this.level * 2.5, dt);
    // reduced motion: nothing runs round him; "didn't get that" still shows, standing still
    const gap = clamp(this.gap.step(calm && look.run ? 0 : look.gap, dt), 0, 1);
    if (look.gap) this.strokes = look.strokes; // a whole line keeps its strokes while it closes up
    this.t += dt * (calm ? 0.25 : 1);
    this.orbit = (this.orbit + dt * look.run) % 1;
    if (this.pulse >= 0 && (this.pulse += dt / PULSE) >= 1) this.pulse = -1;
    if (this.wobble >= 0 && (this.wobble += dt / WOBBLE) >= 1) this.wobble = -1;

    const out = this.leaving ? Math.max(0, 1 - this.leaving / FADE) : 1; // back into him
    const wob = this.wobble >= 0 && !calm ? Math.sin(this.wobble * Math.PI * 5) * 7 * (1 - this.wobble) ** 1.2 : 0;
    const ring = this.pulse >= 0 && !calm ? 1 - (1 - this.pulse) ** 2.2 : 0;
    const level = calm ? this.level * 0.25 : this.level, show = Math.min(1, far / 3) * Math.min(1, out * 3);
    if (this.plain) {
      this.plain.style.opacity = String(show);
      this.plain.style.transform = `translate(${this.b.pose.x + wob}px,${this.b.pose.y}px) scale(${0.9 + (far * out) / 80})`;
      this.plain.style.borderStyle = gap > 0.1 ? "dashed" : "solid";
      return;
    }
    this.paint({ t: this.t % 1000, far: far * out, level: level * out, strokes: this.strokes, gap, orbit: this.orbit, pulse: ring, show, shake: wob, quiet: calm ? 1 : 0 });
  };

  /** One picture of the light: his outline, the distance from it, the line. */
  private paint(line: Record<string, number>) {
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
    const L = g.line;
    gl.useProgram(L.p);
    gl.bindTexture(gl.TEXTURE_2D, from.tex);
    const p = this.b.pose;
    gl.uniform2f(L.u("res"), cw, ch);
    gl.uniform2f(L.u("mid"), CX + p.x, GROUND - 112 + p.y);
    for (const [k, v] of Object.entries(line))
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
      return { gl, seed: prog(SEED), jump: prog(JUMP), dist: prog(DIST), blur: prog(BLUR), line: prog(LINE), mask: texture(), a: target(), b: target() };
    } catch (e) { console.warn("aura:", e); return null; }
  }

  private plainRing() {
    const d = this.plain = document.createElement("div");
    d.style.cssText = `position:absolute;box-sizing:border-box;left:${CX - 95}px;top:${GROUND - 245}px;width:190px;height:255px;border-radius:50%;pointer-events:none;`
      + "background:#fff;border:3px solid #161313;box-shadow:0 0 0 1.5px #fff";
    this.b.rig.svg.before(d);
  }
}
