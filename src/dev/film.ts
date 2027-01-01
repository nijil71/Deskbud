// Dev-only: steps actions at a fixed frame rate and lays the frames out as a contact sheet, so motion
// can be judged like an animator's spacing chart (scripts/film.mjs takes the picture).
//   film.html?a=wave,hop&fps=30&every=2&cell=0.42&onion=1
// a      comma list of actions; name:json-args allowed (hop, wave:{"text":""}); a leading < faces him left
// fps    simulation step (10 = the idle rate on a real desktop)
// every  draw every Nth frame;  max  frames per row (default 28)
// view   x,y,w,h: the part of his drawing shown (default: his box);  bg  white (default), dark or busy
// onion  also draw all frames of each action stacked in one cell (arcs and spacing at a glance)
import "./tauri-stub";

const { Buddy } = await import("../buddy/buddy");
const { registerCore } = await import("../buddy/anims/core");
const { registerLife } = await import("../buddy/anims/life");
const { registerWork } = await import("../buddy/anims/work");
const { registerPlay } = await import("../buddy/anims/play");
const { registerClaude } = await import("../buddy/anims/claude");
const { registerCrazy } = await import("../buddy/anims/crazy");
const { registerVoice } = await import("../buddy/anims/voice");
const { Aura } = await import("../buddy/aura");
const { W, H, GROUND } = await import("../buddy/rig");
await import("../style.css");

const q = new URLSearchParams(location.search);
const fps = +(q.get("fps") ?? 30), every = +(q.get("every") ?? 2), cell = +(q.get("cell") ?? 0.42), max = +(q.get("max") ?? 28);
const CAPTURE_SECONDS = Number(q.get("seconds"));
const FRAME_LIMIT = Number.isFinite(CAPTURE_SECONDS) && CAPTURE_SECONDS > 0 ? Math.min(600, Math.ceil(CAPTURE_SECONDS * fps)) : 600;
const onion = q.get("onion") === "1";
const lead = +(q.get("lead") ?? 0.6); // seconds of idle before the action, so blend-in shows
const view = (q.get("view") ?? `0,40,${W},${H - 60}`).split(",").map(Number);
const list = (q.get("a") ?? "wave").split(/,(?![^{]*})/);

// deterministic randomness: same sheet every run
let seed = 7;
Math.random = () => ((seed = (seed * 1103515245 + 12345) % 2 ** 31) / 2 ** 31);

const sheet = document.getElementById("sheet")!;
const BG: Record<string, string> = {
  dark: "#10141c",
  busy: "repeating-linear-gradient(0deg,#0000 0 11px,#0003 11px 13px),repeating-linear-gradient(90deg,#2f6f5e 0 90px,#d8b26a 90px 150px,#8a3f4d 150px 230px,#e9e4d8 230px 300px)",
};
if (BG[q.get("bg") ?? ""]) document.body.style.setProperty("background", BG[q.get("bg")!], "important");
const cw = view[2] * cell, ch = view[3] * cell;
let uid = 0;
/** The outline behind him (aura.ts), copied while it's still in the canvas (same task it was drawn in). */
const snapGlow = (live: HTMLElement) => {
  const from = live.querySelector("canvas");
  if (!from || from.style.display === "none") return null;
  const c = document.createElement("canvas"), k = 1.5, s = from.width / W;
  c.width = cw * k; c.height = ch * k; c.style.width = `${cw}px`;
  c.getContext("2d")!.drawImage(from, view[0] * s, view[1] * s, view[2] * s, view[3] * s, 0, 0, c.width, c.height);
  return c;
};
const snap = (svg: SVGSVGElement) => {
  const n = uid++;
  const html = svg.outerHTML.replace(/rg(\d+)_/g, `rg$1f${n}_`);
  const t = document.createElement("template");
  t.innerHTML = html;
  const s = t.content.firstElementChild as SVGSVGElement;
  s.setAttribute("viewBox", view.join(" "));
  s.setAttribute("width", String(cw)); s.setAttribute("height", String(ch));
  return s;
};

for (const entry of list) {
  const left = entry.startsWith("<"), item = left ? entry.slice(1) : entry;
  const [name, json] = item.includes(":") ? [item.slice(0, item.indexOf(":")), item.slice(item.indexOf(":") + 1)] : [item, ""];
  const live = document.getElementById("live")!;
  live.innerHTML = "";
  const b = new Buddy(live);
  registerCore(b); registerLife(b); registerWork(b); registerPlay(b); registerClaude(b); registerCrazy(b); (await import("../buddy/anims/desk")).registerDesk(b); (await import("../buddy/anims/place")).registerPlace(b); registerVoice(b); (await import("../buddy/anims/point")).registerPoint(b);
  b.say = () => {};
  await b.world.init();
  const dt = 1 / fps;
  const tick = (b as any).tick.bind(b);
  b.time = 10; // past start-up
  if (left) b.facing = -1;
  void b.play("idle", undefined, { force: true });
  for (let t = 0; t < lead; t += dt) tick(dt);
  let args = json ? JSON.parse(json) : undefined;
  if (name === "voice") {
    // a made-up conversation: args.say = [[seconds, state], …]; "listen" hears syllables
    const say: [number, string][] = args?.say ?? [[0, "listen"], [1.9, "think"], [3.2, "do"], [4.1, "done"], [5.4, "listen"], [6.9, "huh"], [8.2, "listen"], [9.2, "bye"]];
    const t0 = b.time;
    args = { ...args, get: () => {
      const t = b.time - t0, now = [...say].reverse().find((s) => s[0] <= t) ?? say[0];
      return { state: now[1], level: now[1] === "listen" && t > 0.6 ? Math.max(0, Math.sin(t * 11)) * (0.55 + 0.4 * Math.sin(t * 2.3)) : 0 };
    } };
    const glow = new Aura(b), get = args.get;
    glow.show(() => { const n = get(); if (n.state === "bye") queueMicrotask(() => glow.hide()); return n; }, args.calm);
  }
  void b.play(name, args, { force: true });
  const act = b.actionName;
  const frames: SVGSVGElement[] = [];
  const glows = new Map<SVGSVGElement, HTMLCanvasElement>();
  const times: number[] = [];
  let f = 0, after = 0;
  while (f < FRAME_LIMIT && after < 0.5 * fps) {
    b.time += dt;
    tick(dt);
    await null; // promises settle between frames, as they do live
    if (f % every === 0) { const s = snap(b.rig.svg), g = snapGlow(live); frames.push(s); times.push(f * dt); if (g) glows.set(s, g); }
    f++;
    if (b.actionName !== act) after++; // ended (promises resolve too late to see here)
  }
  const row = document.createElement("div");
  row.className = "row";
  row.innerHTML = `<h3>${name}<small>${fps} fps · every ${every}<br>${(f * dt).toFixed(2)} s</small></h3>`;
  sheet.appendChild(row);
  const addCell = (svgs: SVGSVGElement[], label: string, cls = "") => {
    const c = document.createElement("div");
    c.className = `cell ${cls}`;
    c.style.width = `${cw}px`; c.style.height = `${ch}px`;
    const g = document.createElement("div");
    g.className = "ground"; g.style.top = `${(GROUND - view[1]) * cell}px`;
    c.appendChild(g);
    for (const s of svgs) { if (glows.has(s)) c.appendChild(glows.get(s)!); c.appendChild(s); }
    const sp = document.createElement("span"); sp.textContent = label; c.appendChild(sp);
    row.appendChild(c);
  };
  if (onion) {
    const all = frames.map((s, i) => {
      const t = document.createElement("template");
      t.innerHTML = s.outerHTML.replace(/(rg\d+f\d+)_/g, "$1o_");
      const c = t.content.firstElementChild as SVGSVGElement;
      if (i % 4 === 0) c.classList.add("key");
      return c;
    });
    addCell(all, "onion");
  }
  frames.slice(0, max).forEach((s, i) => addCell([s], times[i].toFixed(2)));
  if (frames.length > max) {
    // wrap
    let r = row;
    for (let i = max; i < frames.length; i += max) {
      r = document.createElement("div"); r.className = "row"; r.innerHTML = `<h3></h3>`; sheet.appendChild(r);
      frames.slice(i, i + max).forEach((s, j) => {
        const c = document.createElement("div"); c.className = "cell"; c.style.width = `${cw}px`; c.style.height = `${ch}px`;
        const g = document.createElement("div"); g.className = "ground"; g.style.top = `${(GROUND - view[1]) * cell}px`; c.appendChild(g);
        if (glows.has(s)) c.appendChild(glows.get(s)!);
        c.appendChild(s);
        const sp = document.createElement("span"); sp.textContent = times[i + j].toFixed(2); c.appendChild(sp);
        r.appendChild(c);
      });
    }
  }
  (b as any).running = false;
}
document.getElementById("live")!.remove();
(window as any).filmReady = { w: document.documentElement.scrollWidth, h: document.documentElement.scrollHeight };
export {};
