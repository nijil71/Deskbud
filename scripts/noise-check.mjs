// Background noise check: renders each sound offline in headless Edge (nothing reaches your
// speakers) and prints its loudness, peak and spectral balance, plus whether it has any clicks.
//   node scripts/noise-check.mjs
import { createServer } from "vite";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const EDGE = [
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
].find(existsSync);
if (!EDGE) { console.error("Microsoft Edge not found"); process.exit(1); }

const server = await createServer({ server: { port: 1432, strictPort: false }, logLevel: "error" });
await server.listen();
const url = `http://localhost:${server.config.server.port}/bench.html`;
const profile = mkdtempSync(join(tmpdir(), "deskbud-noise-"));
const port = 9300 + Math.floor(Math.random() * 500);
const edge = spawn(EDGE, [
  "--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`, "--no-first-run", "--mute-audio", url,
], { stdio: "ignore" });

const cleanup = async () => {
  try { execFileSync("taskkill", ["/PID", String(edge.pid), "/T", "/F"], { stdio: "ignore" }); } catch {}
  const ps = `Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like '*${profile.replace(/'/g, "''")}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`;
  try { execFileSync("powershell", ["-NoProfile", "-Command", ps], { stdio: "ignore" }); } catch {}
  await server.close();
  await new Promise((r) => setTimeout(r, 1500));
  try { rmSync(profile, { recursive: true, force: true }); } catch {}
};

// runs in the page
const probe = async (base) => {
  const { build, NOISE_KINDS } = await import(base + "/src/services/noise.ts");
  const sr = 48000, secs = 20;
  const out = {};
  for (const { id } of NOISE_KINDS) {
    const ctx = new OfflineAudioContext(1, sr * secs, sr);
    build(ctx, id, ctx.destination);
    const d = (await ctx.startRendering()).getChannelData(0).slice(sr * 2); // skip filter warm-up
    let sum = 0, peak = 0, nan = 0, jump = 0, dc = 0;
    for (let i = 0; i < d.length; i++) {
      const v = d[i];
      if (!Number.isFinite(v)) { nan++; continue; }
      sum += v * v; dc += v; peak = Math.max(peak, Math.abs(v));
    }
    const rms = Math.sqrt(sum / d.length);
    // clicks: sample-to-sample steps far beyond what this sound normally does
    let dsum = 0;
    for (let i = 1; i < d.length; i++) dsum += (d[i] - d[i - 1]) ** 2;
    const drms = Math.sqrt(dsum / d.length);
    for (let i = 1; i < d.length; i++) if (Math.abs(d[i] - d[i - 1]) > 8 * drms + 1e-6) jump++;
    // energy below 250 Hz vs above 2 kHz (one-pole splits; enough to tell brown from pink)
    let lo = 0, hi = 0, l = 0, h = 0, prev = 0;
    const al = 1 - Math.exp(-2 * Math.PI * 250 / sr), ah = Math.exp(-2 * Math.PI * 2000 / sr);
    for (let i = 0; i < d.length; i++) { l += al * (d[i] - l); lo += l * l; h = ah * (h + d[i] - prev); prev = d[i]; hi += h * h; }
    // slow loudness swing (waves/rain should breathe, noise shouldn't): RMS per second
    const per = [];
    for (let s = 0; s + sr <= d.length; s += sr) { let e = 0; for (let i = s; i < s + sr; i++) e += d[i] * d[i]; per.push(Math.sqrt(e / sr)); }
    out[id] = {
      rmsDb: +(20 * Math.log10(rms)).toFixed(1), peak: +peak.toFixed(3), nan, clicks: jump, dc: +(dc / d.length).toFixed(4),
      loHiDb: +(10 * Math.log10(lo / Math.max(hi, 1e-12))).toFixed(1),
      swingDb: +(20 * Math.log10(Math.max(...per) / Math.min(...per))).toFixed(1),
    };
  }
  return out;
};

try {
  let ws;
  for (let i = 0; i < 100 && !ws; i++) {
    await new Promise((r) => setTimeout(r, 200));
    try {
      const pages = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      ws = pages.find((p) => p.type === "page" && p.url.includes("bench.html"))?.webSocketDebuggerUrl;
    } catch {}
  }
  if (!ws) throw new Error("couldn't connect to headless Edge");
  const sock = new WebSocket(ws);
  await new Promise((r, j) => { sock.onopen = r; sock.onerror = j; });
  let id = 0;
  const evaluate = (expression) => new Promise((resolve) => {
    const my = ++id;
    sock.onmessage = (ev) => { const m = JSON.parse(ev.data); if (m.id === my) resolve(m); };
    sock.send(JSON.stringify({ id: my, method: "Runtime.evaluate", params: { expression, awaitPromise: true, returnByValue: true } }));
  });
  // the page must have loaded (an evaluate on the initial blank document can't import from vite)
  for (let i = 0; i < 50; i++) {
    const r = await evaluate("location.href + ' ' + document.readyState");
    if (/bench\.html complete$/.test(r.result?.result?.value ?? "")) break;
    await new Promise((r) => setTimeout(r, 200));
  }
  const res = await evaluate(`(${probe})(${JSON.stringify(new URL(url).origin)})`);
  sock.close();
  if (!res.result?.result) throw new Error(JSON.stringify(res).slice(0, 600));
  if (res.result?.exceptionDetails) throw new Error(JSON.stringify(res.result.exceptionDetails));
  console.table(res.result.result.value);
  console.log("rmsDb/peak before the volume slider (master gain = 0.6 × volume²). loHiDb = energy <250 Hz vs >2 kHz.");
} finally {
  await cleanup();
}
