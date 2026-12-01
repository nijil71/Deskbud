// Dance contact sheets: renders every dance move at fixed beat positions in headless Edge (no window
// on your desktop) and tiles them with ffmpeg, one sheet per style. Rows are moves; columns walk
// through two beats in quarter-beat steps (the 1st and 5th columns are on the beat).
//   npm run dance-preview                 → <tmp>/deskbud-dance/<style>.png (path printed)
//   npm run dance-preview -- --out dir    → somewhere else
//   npm run dance-preview -- --live       → end to end: simulated beat estimates drive the real
//                                           dance; checks his feet land on the beat (exit code 1 if not)
//   npm run dance-preview -- --arms       → arm-angle calibration sheet
// Needs Microsoft Edge and ffmpeg (winget install Gyan.FFmpeg).
import { createServer } from "vite";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const OUT = arg("--out", join(tmpdir(), "deskbud-dance"));
const STYLES = { sway: 2, chill: 2, groove: 3, bounce: 3, disco: 3, rock: 2 }; // moves per style (buddy/dance.ts MOVES)
const SECTION = 32;
const STEPS = [0, 0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75];
const SCENE = { w: 320, h: 300 };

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
const url = `http://localhost:${server.config.server.port}/dance.html`;
const profile = mkdtempSync(join(tmpdir(), "deskbud-dance-"));
const frames = mkdtempSync(join(tmpdir(), "deskbud-dance-frames-"));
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
  await send("Emulation.setDeviceMetricsOverride", { width: SCENE.w, height: SCENE.h, deviceScaleFactor: 1, mobile: false });
  const LIVE = process.argv.includes("--live");
  await send("Page.navigate", { url: LIVE ? `${url}?live=1` : url });
  for (let i = 0; i < 150 && !(await js("!!window.demoReady")); i++) await wait(100);
  if (!(await js("!!window.demoReady"))) throw new Error("preview page didn't start (see src/dev/dance-preview.ts)");
  await wait(600);

  mkdirSync(OUT, { recursive: true });
  if (LIVE) {
    // let it find the beat and dance for a while, then check the landings against the true beats
    await wait(12_000);
    const { samples, truth } = await js("({ samples: window.samples, truth: window.truth })");
    const dancing = samples.filter((s) => s.name === "dance");
    const startedAt = dancing.length ? (dancing[0].t - samples[0].t) / 1000 : NaN;
    const late = dancing.filter((s) => s.t > dancing[0].t + 4000); // after it has settled
    // landing = the moment his feet touch down: the highest y (y < 0 is up) right around each beat
    const errs = [];
    for (let k = Math.ceil((late[0].t - truth.T0) / truth.P); truth.T0 + k * truth.P < late[late.length - 1].t - truth.P; k++) {
      const beat = truth.T0 + k * truth.P;
      const near = late.filter((s) => Math.abs(s.t - beat) < truth.P * 0.45);
      if (near.length < 3) continue;
      const land = near.reduce((a, s) => (s.y > a.y ? s : a));
      errs.push(land.t - beat);
    }
    const mean = errs.reduce((a, b) => a + b, 0) / errs.length;
    const worst = Math.max(...errs.map(Math.abs));
    const fps = dancing.length / ((dancing[dancing.length - 1].t - dancing[0].t) / 1000);
    console.log(`started dancing ${startedAt.toFixed(1)} s in · ${errs.length} landings checked · mean ${mean.toFixed(1)} ms, worst ${worst.toFixed(1)} ms off the beat · ${fps.toFixed(0)} samples/s`);
    if (!(startedAt < 4) || !(Math.abs(mean) < 25) || !(worst < 60)) { console.error("✗ not on the beat"); process.exitCode = 1; }
    else console.log("✓ lands on the beat");
  } else if (process.argv.includes("--arms")) {
    // calibration: right arm at shoulder angles (columns) × elbow angles (rows)
    const A1 = [-90, -50, -20, 0, 30, 60, 90, 118, 145], A2 = [-80, -40, 0, 34, 70];
    const dir = join(frames, "arms");
    mkdirSync(dir, { recursive: true });
    let n = 0;
    for (const a2 of A2) for (const a1 of A1) {
      await js(`window.pv = { raw: { aR1: ${a1}, aR2: ${a2}, aL1: 8, aL2: 6 } }`);
      await wait(200);
      const shot = await send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(dir, `f${String(n++).padStart(3, "0")}.png`), Buffer.from(shot.data, "base64"));
    }
    execFileSync(ffmpeg, ["-y", "-v", "error", "-i", join(dir, "f%03d.png"), "-vf", `crop=280:270:20:20,scale=110:-1,tile=${A1.length}x${A2.length}:padding=4:color=white`, "-frames:v", "1", join(OUT, "arms.png")]);
    console.log(`✓ ${join(OUT, "arms.png")} (columns aR1 ${A1.join(" ")}; rows aR2 ${A2.join(" ")})`);
    process.exitCode = 0;
  } else for (const [style, moves] of Object.entries(STYLES)) {
    const dir = join(frames, style);
    mkdirSync(dir, { recursive: true });
    let n = 0;
    for (let m = 0; m < moves; m++) {
      for (const s of STEPS) {
        await js(`window.pv = { style: ${JSON.stringify(style)}, beats: ${m * SECTION + 4 + s}, energy: 0.85, sinceDrop: Infinity }`);
        await wait(260); // a few frames for hair springs and the like to follow
        const shot = await send("Page.captureScreenshot", { format: "png" });
        writeFileSync(join(dir, `f${String(n++).padStart(3, "0")}.png`), Buffer.from(shot.data, "base64"));
      }
    }
    const out = join(OUT, `${style}.png`);
    execFileSync(ffmpeg, ["-y", "-v", "error", "-i", join(dir, "f%03d.png"), "-vf", `crop=280:270:20:20,scale=130:-1,tile=${STEPS.length}x${moves}:padding=4:color=white`, "-frames:v", "1", out]);
    console.log(`✓ ${out}`);
  }
  // a drop: the big jump over two beats
  if (!LIVE && !process.argv.includes("--arms")) {
  const dir = join(frames, "drop");
  mkdirSync(dir, { recursive: true });
  let n = 0;
  for (const s of STEPS) {
    await js(`window.pv = { style: "bounce", beats: ${4 + s}, energy: 1, sinceDrop: ${s} }`);
    await wait(260);
    const shot = await send("Page.captureScreenshot", { format: "png" });
    writeFileSync(join(dir, `f${String(n++).padStart(3, "0")}.png`), Buffer.from(shot.data, "base64"));
  }
  execFileSync(ffmpeg, ["-y", "-v", "error", "-i", join(dir, "f%03d.png"), "-vf", `crop=280:270:20:20,scale=130:-1,tile=${STEPS.length}x1:padding=4:color=white`, "-frames:v", "1", join(OUT, "drop.png")]);
  console.log(`✓ ${join(OUT, "drop.png")}`);
  }
} finally {
  await cleanup();
}
