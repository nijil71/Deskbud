// Filmstrips: any action stepped at a fixed frame rate, frame by frame, in headless Edge (no window on
// your desktop). For judging spacing, arcs, holds and settles the way an animator reads a dope sheet.
//   npm run film -- wave,hop               → <tmp>/deskbud-film/film.png (path printed)
//   npm run film -- wave --fps 10 --every 1 --onion
//   npm run film -- "walk:{\"x\":400}" --out dir --name walk
// Needs Microsoft Edge.
import { createServer } from "vite";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const arg = (k, d) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : d; };
const anims = process.argv[2] && !process.argv[2].startsWith("--") ? process.argv[2] : "wave";
const OUT = arg("--out", join(tmpdir(), "deskbud-film"));
const NAME = arg("--name", "film");
const qs = new URLSearchParams({ a: anims, seconds: arg("--seconds", "0"), fps: arg("--fps", "30"), every: arg("--every", "2"), cell: arg("--cell", "0.42"), max: arg("--max", "28"), lead: arg("--lead", "0.6"), onion: process.argv.includes("--onion") ? "1" : "0" });

if (arg("--bg")) qs.set("bg", arg("--bg"));       // white, dark or busy
if (arg("--view")) qs.set("view", arg("--view")); // x,y,w,h of his drawing, for actions that leave his box

const EDGE = ["C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "C:/Program Files/Microsoft/Edge/Application/msedge.exe", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"].find(existsSync);
if (!EDGE) { console.error("Microsoft Edge not found"); process.exit(1); }

const server = await createServer({ server: { port: 1434, strictPort: false }, logLevel: "error" });
await server.listen();
const url = `http://localhost:${server.config.server.port}/film.html?${qs}`;
const profile = mkdtempSync(join(tmpdir(), "deskbud-film-"));
const port = 9300 + Math.floor(Math.random() * 500);
const edge = spawn(EDGE, ["--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "--no-first-run", "--hide-scrollbars", "--window-size=1600,900", "about:blank"], { stdio: "ignore" });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

const cleanup = async () => {
  if (process.platform === "win32") {
  try { execFileSync("taskkill", ["/PID", String(edge.pid), "/T", "/F"], { stdio: "ignore" }); } catch {}
  const ps = `Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like '*${profile.replace(/'/g, "''")}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`;
  try { execFileSync("powershell", ["-NoProfile", "-Command", ps], { stdio: "ignore" }); } catch {}
  } else edge.kill("SIGTERM");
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
  await send("Runtime.enable");
  sock.addEventListener("message", (ev) => {
    const m = JSON.parse(ev.data);
    if (m.method === "Runtime.exceptionThrown") console.error("page error:", m.params.exceptionDetails?.exception?.description ?? m.params.exceptionDetails?.text);
  });
  await send("Page.navigate", { url });
  let size;
  for (let i = 0; i < 300 && !(size = await js("window.filmReady")); i++) await wait(100);
  if (!size) throw new Error("film page didn't finish (see src/dev/film.ts)");
  await send("Emulation.setDeviceMetricsOverride", { width: size.w, height: size.h, deviceScaleFactor: 1.5, mobile: false });
  await wait(300);
  const shot = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true, clip: { x: 0, y: 0, width: size.w, height: size.h, scale: 1 } });
  mkdirSync(OUT, { recursive: true });
  const out = join(OUT, `${NAME}.png`);
  writeFileSync(out, Buffer.from(shot.data, "base64"));
  console.log(`✓ ${out}`);
} finally {
  await cleanup();
}
