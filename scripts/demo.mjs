// README demo GIF: plays src/dev/demo.ts in headless Edge (no window on your desktop), records it
// frame by frame and turns it into docs/demo.gif with ffmpeg.
//   npm run demo                 → docs/demo.gif (600 px wide)
//   npm run demo -- --fps 12     → fewer frames, smaller file
// Needs Microsoft Edge and ffmpeg (winget install Gyan.FFmpeg).
import { createServer } from "vite";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const FPS = Number(arg("--fps", 15));
const OUT = arg("--out", "docs/demo.gif");
const WIDTH = Number(arg("--width", 600));
const SCENE = { w: 640, h: 360 };
const DPR = 2; // record at 2x, scale down: crisp lines

const EDGE = ["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe"].find(existsSync);
if (!EDGE) { console.error("Microsoft Edge not found"); process.exit(1); }
const ffmpeg = (() => {
  try { execFileSync("ffmpeg", ["-version"], { stdio: "ignore" }); return "ffmpeg"; } catch {}
  const links = join(process.env.LOCALAPPDATA ?? "", "Microsoft/WinGet/Links/ffmpeg.exe");
  if (existsSync(links)) return links;
  console.error("ffmpeg not found (winget install Gyan.FFmpeg)"); process.exit(1);
})();

const server = await createServer({ server: { port: 1432, strictPort: false }, logLevel: "error" });
await server.listen();
const url = `http://localhost:${server.config.server.port}/demo.html`;
const profile = mkdtempSync(join(tmpdir(), "deskbud-demo-"));
const frames = mkdtempSync(join(tmpdir(), "deskbud-demo-frames-"));
const port = 9300 + Math.floor(Math.random() * 500);
const edge = spawn(EDGE, ["--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "--no-first-run", "--hide-scrollbars", `--window-size=${SCENE.w},${SCENE.h}`, "about:blank"], { stdio: "ignore" });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

const cleanup = async () => {
  try { execFileSync("taskkill", ["/PID", String(edge.pid), "/T", "/F"], { stdio: "ignore" }); } catch {}
  const ps = `Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like '*${profile.replace(/'/g, "''")}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`;
  try { execFileSync("powershell", ["-NoProfile", "-Command", ps], { stdio: "ignore" }); } catch {}
  await server.close();
  await wait(1200);
  for (const d of [profile, frames]) try { rmSync(d, { recursive: true, force: true }); } catch {}
};

try {
  let ws;
  for (let i = 0; i < 100 && !ws; i++) {
    await wait(200);
    try { ws = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((p) => p.type === "page")?.webSocketDebuggerUrl; } catch {}
  }
  if (!ws) throw new Error("couldn't connect to headless Edge");
  const sock = new WebSocket(ws);
  await new Promise((r, j) => { sock.onopen = r; sock.onerror = j; });
  let id = 0;
  const send = (method, params = {}) => new Promise((resolve) => {
    const my = ++id;
    sock.addEventListener("message", function h(ev) {
      const m = JSON.parse(ev.data);
      if (m.id === my) { sock.removeEventListener("message", h); resolve(m.result); }
    });
    sock.send(JSON.stringify({ id: my, method, params }));
  });
  const js = async (expr) => (await send("Runtime.evaluate", { expression: expr, returnByValue: true }))?.result?.value;

  await send("Emulation.setDeviceMetricsOverride", { width: SCENE.w, height: SCENE.h, deviceScaleFactor: DPR, mobile: false });
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "no-preference" }] });
  await send("Page.navigate", { url });
  for (let i = 0; i < 150 && !(await js("!!window.demoReady")); i++) await wait(100);
  if (!(await js("!!window.demoReady"))) throw new Error("demo page didn't start (see src/dev/demo.ts)");

  // Edge pushes a frame every time the page repaints (one screenshot per request manages ~3 fps);
  // note when each arrived and resample to an even FPS afterwards
  const shots = [];
  const t0 = Date.now();
  sock.addEventListener("message", (ev) => {
    const m = JSON.parse(ev.data);
    if (m.method !== "Page.screencastFrame") return;
    shots.push({ t: Date.now() - t0, data: m.params.data });
    sock.send(JSON.stringify({ id: ++id, method: "Page.screencastFrameAck", params: { sessionId: m.params.sessionId } }));
  });
  await send("Page.startScreencast", { format: "png", everyNthFrame: 1 });
  while (!(await js("!!window.demoDone")) && Date.now() - t0 < 60_000) await wait(200);
  await send("Page.stopScreencast");
  if (!shots.length) throw new Error("no frames captured");
  console.log(`captured ${shots.length} frames in ${((Date.now() - t0) / 1000).toFixed(1)} s`);

  // even FPS: for each output tick, the latest frame captured by then
  const total = shots[shots.length - 1].t;
  let k = 0, n = 0;
  for (let t = 0; t <= total; t += 1000 / FPS) {
    while (k + 1 < shots.length && shots[k + 1].t <= t) k++;
    writeFileSync(join(frames, `f${String(n++).padStart(5, "0")}.png`), Buffer.from(shots[k].data, "base64"));
  }
  mkdirSync(join(OUT, ".."), { recursive: true });
  const palette = join(frames, "palette.png");
  const scale = `fps=${FPS},scale=${WIDTH}:-1:flags=lanczos`;
  execFileSync(ffmpeg, ["-y", "-v", "error", "-framerate", String(FPS), "-i", join(frames, "f%05d.png"), "-vf", `${scale},palettegen=stats_mode=diff:max_colors=128`, palette]);
  execFileSync(ffmpeg, ["-y", "-v", "error", "-framerate", String(FPS), "-i", join(frames, "f%05d.png"), "-i", palette,
    "-lavfi", `${scale}[x];[x][1:v]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle`, "-loop", "0", OUT]);
  console.log(`✓ ${OUT}: ${n} frames at ${FPS} fps, ${(statSync(OUT).size / 1024 / 1024).toFixed(2)} MB`);
} finally {
  await cleanup();
}
