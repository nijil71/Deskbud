// Product Hunt video: plays src/dev/video.ts (video.html) in headless Edge, records it frame by frame
// and writes an MP4 (for YouTube / the PH video field) and a GIF (for the PH gallery, ≤ 10 MB).
//   npm run video                          → marketing/deskbud-claude.mp4 + .gif
//   npm run video -- --gif-width 800       → a smaller GIF
// Needs Microsoft Edge and ffmpeg (winget install Gyan.FFmpeg). Same recorder as scripts/demo.mjs.
import { createServer } from "vite";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const FPS = 30;
const OUT = arg("--out", "marketing/deskbud-claude");
const GIF_W = Number(arg("--gif-width", 960)), GIF_FPS = Number(arg("--gif-fps", 12));
const SCENE = { w: 1280, h: 720 };
const DPR = 1.5; // 1920×1080

const EDGE = ["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe"].find(existsSync);
if (!EDGE) { console.error("Microsoft Edge not found"); process.exit(1); }
const ffmpeg = (() => {
  try { execFileSync("ffmpeg", ["-version"], { stdio: "ignore" }); return "ffmpeg"; } catch {}
  const links = join(process.env.LOCALAPPDATA ?? "", "Microsoft/WinGet/Links/ffmpeg.exe");
  if (existsSync(links)) return links;
  console.error("ffmpeg not found (winget install Gyan.FFmpeg)"); process.exit(1);
})();

const server = await createServer({ server: { port: 1433, strictPort: false }, logLevel: "error" });
await server.listen();
const url = `http://localhost:${server.config.server.port}/video.html`;
const profile = mkdtempSync(join(tmpdir(), "deskbud-video-"));
const frames = mkdtempSync(join(tmpdir(), "deskbud-video-frames-"));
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
  const errors = [];
  sock.addEventListener("message", (ev) => {
    const m = JSON.parse(ev.data);
    if (m.method === "Runtime.exceptionThrown") errors.push(JSON.stringify(m.params.exceptionDetails).slice(0, 600));
  });
  const send = (method, params = {}) => new Promise((resolve) => {
    const my = ++id;
    sock.addEventListener("message", function h(ev) {
      const m = JSON.parse(ev.data);
      if (m.id === my) { sock.removeEventListener("message", h); resolve(m.result); }
    });
    sock.send(JSON.stringify({ id: my, method, params }));
  });
  const js = async (expr) => (await send("Runtime.evaluate", { expression: expr, returnByValue: true }))?.result?.value;

  await send("Runtime.enable");
  await send("Emulation.setDeviceMetricsOverride", { width: SCENE.w, height: SCENE.h, deviceScaleFactor: DPR, mobile: false });
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "no-preference" }] });
  await send("Page.navigate", { url });
  for (let i = 0; i < 150 && !(await js("!!window.videoReady")); i++) await wait(100);
  if (!(await js("!!window.videoReady"))) throw new Error(`video page didn't start (see src/dev/video.ts)\n${errors.join("\n")}`);

  // Edge pushes a frame on every repaint; note when each arrived and resample to an even FPS afterwards
  const shots = [];
  let t0 = 0;
  sock.addEventListener("message", (ev) => {
    const m = JSON.parse(ev.data);
    if (m.method !== "Page.screencastFrame") return;
    shots.push({ t: Date.now(), data: m.params.data });
    sock.send(JSON.stringify({ id: ++id, method: "Page.screencastFrameAck", params: { sessionId: m.params.sessionId } }));
  });
  await send("Page.startScreencast", { format: "png", everyNthFrame: 1, maxWidth: SCENE.w * DPR, maxHeight: SCENE.h * DPR });
  while (!(await js("!!window.videoStart"))) await wait(20);
  t0 = Date.now();
  const start = Date.now();
  while (!(await js("!!window.videoDone")) && Date.now() - start < 90_000) await wait(100);
  await send("Page.stopScreencast");
  if (errors.length) console.warn("page errors:\n" + errors.join("\n"));
  const kept = shots.filter((s, i) => s.t >= t0 || shots[i + 1]?.t > t0).map((s) => ({ ...s, t: Math.max(0, s.t - t0) }));
  if (!kept.length) throw new Error("no frames captured");
  const total = kept[kept.length - 1].t;
  console.log(`captured ${kept.length} frames over ${(total / 1000).toFixed(1)} s (${(kept.length / (total / 1000)).toFixed(1)} fps)`);

  let k = 0, n = 0;
  for (let t = 0; t <= total; t += 1000 / FPS) {
    while (k + 1 < kept.length && kept[k + 1].t <= t) k++;
    writeFileSync(join(frames, `f${String(n++).padStart(5, "0")}.png`), Buffer.from(kept[k].data, "base64"));
  }
  mkdirSync(join(OUT, ".."), { recursive: true });
  const input = ["-framerate", String(FPS), "-i", join(frames, "f%05d.png")];
  const mp4 = `${OUT}.mp4`, gif = `${OUT}.gif`;
  execFileSync(ffmpeg, ["-y", "-v", "error", ...input, "-vf", "scale=1920:1080:flags=lanczos,format=yuv420p", "-c:v", "libx264", "-preset", "slow", "-crf", "18", "-movflags", "+faststart", mp4]);
  const palette = join(frames, "palette.png");
  const scale = `fps=${GIF_FPS},scale=${GIF_W}:-1:flags=lanczos`;
  execFileSync(ffmpeg, ["-y", "-v", "error", ...input, "-vf", `${scale},palettegen=stats_mode=diff:max_colors=96`, palette]);
  execFileSync(ffmpeg, ["-y", "-v", "error", ...input, "-i", palette,
    "-lavfi", `${scale}[x];[x][1:v]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle`, "-loop", "0", gif]);
  const mb = (f) => (statSync(f).size / 1024 / 1024).toFixed(2);
  console.log(`✓ ${mp4}: ${n} frames at ${FPS} fps, ${mb(mp4)} MB`);
  console.log(`✓ ${gif}: ${GIF_W} px at ${GIF_FPS} fps, ${mb(gif)} MB`);
} finally {
  await cleanup();
}
