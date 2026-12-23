// Product Hunt gallery: renders each slide of gallery.html (src/dev/gallery.ts) in headless Edge
// (no window on your desktop) and saves it as a PNG.
//   npm run gallery                    → marketing/gallery/01.png … (2540×1520, 2x of PH's 1270×760)
//   npm run gallery -- --scale 1       → 1270×760
//   npm run gallery -- --only 3        → just slide 3
// Needs Microsoft Edge.
import { createServer } from "vite";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const OUT = arg("--out", "marketing/gallery");
const DPR = Number(arg("--scale", 2));
const ONLY = arg("--only", "");
const SIZE = { w: 1270, h: 760 };

const EDGE = ["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe"].find(existsSync);
if (!EDGE) { console.error("Microsoft Edge not found"); process.exit(1); }

const server = await createServer({ server: { port: 1433, strictPort: false }, logLevel: "error" });
await server.listen();
const SET = arg("--set", "");   // --set kaggle → the Kaggle writeup card
const base = `http://localhost:${server.config.server.port}/gallery.html${SET ? `?set=${SET}&` : "?"}`;
const profile = mkdtempSync(join(tmpdir(), "deskbud-gallery-"));
const port = 9300 + Math.floor(Math.random() * 500);
const edge = spawn(EDGE, ["--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "--no-first-run", "--hide-scrollbars", `--window-size=${SIZE.w},${SIZE.h}`, "about:blank"], { stdio: "ignore" });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

const cleanup = async () => {
  try { execFileSync("taskkill", ["/PID", String(edge.pid), "/T", "/F"], { stdio: "ignore" }); } catch {}
  const ps = `Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like '*${profile.replace(/'/g, "''")}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`;
  try { execFileSync("powershell", ["-NoProfile", "-Command", ps], { stdio: "ignore" }); } catch {}
  await server.close();
  await wait(1200);
  try { rmSync(profile, { recursive: true, force: true }); } catch {}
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

  await send("Emulation.setDeviceMetricsOverride", { width: SIZE.w, height: SIZE.h, deviceScaleFactor: DPR, mobile: false });
  await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "no-preference" }, { name: "prefers-color-scheme", value: "light" }] });
  mkdirSync(OUT, { recursive: true });

  let count = Infinity;
  for (let n = 1; n <= count; n++) {
    if (ONLY && Number(ONLY) !== n) { if (count === Infinity) count = 99; continue; }
    await send("Page.navigate", { url: `${base}slide=${n}` });
    for (let i = 0; i < 200 && !(await js("!!window.slideReady")); i++) await wait(100);
    if (!(await js("!!window.slideReady"))) throw new Error(`slide ${n} didn't get ready (see src/dev/gallery.ts)`);
    count = Math.min(count, await js("window.slideCount"));
    const shot = await send("Page.captureScreenshot", { format: "png", clip: { x: 0, y: 0, width: SIZE.w, height: SIZE.h, scale: 1 } });
    const file = join(OUT, `${String(n).padStart(2, "0")}.png`);
    writeFileSync(file, Buffer.from(shot.data, "base64"));
    console.log(`✓ ${file}`);
  }
} finally {
  await cleanup();
}
