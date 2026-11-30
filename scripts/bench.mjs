// Animation benchmark: runs the real buddy in headless Edge (no window on your desktop) and prints
// frame pacing, per-frame cost and window-move stats for idle / sleep / walk / quick actions.
//   npm run bench                      → table
//   npm run bench -- --out before.json → also save the numbers (compare runs with --compare a.json)
// Headless Chromium paces requestAnimationFrame at ~60 Hz like WebView2, but it's still a proxy:
// use it to compare before/after, not as absolute numbers for your PC.
import { createServer } from "vite";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const arg = (k) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : undefined; };
const EDGE = [
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
].find(existsSync);
if (!EDGE) { console.error("Microsoft Edge not found"); process.exit(1); }

const server = await createServer({ server: { port: 1431, strictPort: false }, logLevel: "error" });
await server.listen();
const url = `http://localhost:${server.config.server.port}/bench.html`;
const profile = mkdtempSync(join(tmpdir(), "deskbud-bench-"));
const port = 9300 + Math.floor(Math.random() * 500);
const edge = spawn(EDGE, [
  "--headless=new", `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`,
  "--no-first-run", "--window-size=400,500", url,
], { stdio: "ignore" });

// Edge spawns renderer/GPU child processes; kill the whole tree or they linger and load the CPU.
const cleanup = async () => {
  try { execFileSync("taskkill", ["/PID", String(edge.pid), "/T", "/F"], { stdio: "ignore" }); } catch {}
  // Edge re-parents some children to a broker, so also end every process using our throwaway profile.
  const ps = `Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like '*${profile.replace(/'/g, "''")}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`;
  try { execFileSync("powershell", ["-NoProfile", "-Command", ps], { stdio: "ignore" }); } catch {}
  await server.close();
  await new Promise((r) => setTimeout(r, 1500));
  try { rmSync(profile, { recursive: true, force: true }); } catch {}
};

try {
  // find the page's DevTools socket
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
  const send = (method, params) => new Promise((resolve) => {
    const my = ++id;
    sock.addEventListener("message", function h(ev) {
      const m = JSON.parse(ev.data);
      if (m.id === my) { sock.removeEventListener("message", h); resolve(m); }
    });
    sock.send(JSON.stringify({ id: my, method, params }));
  });
  // wait for the page to define benchResult, then await it
  let res;
  for (let i = 0; i < 60; i++) {
    const r = await send("Runtime.evaluate", { expression: "window.benchResult", awaitPromise: true, returnByValue: true, timeout: 120000 });
    res = r.result?.result?.value;
    if (res) break;
    await new Promise((r) => setTimeout(r, 500));
  }
  sock.close();
  if (!res) throw new Error("benchmark didn't finish");
  if (res.error) throw new Error(res.error);

  console.table(Object.fromEntries(res.map(({ name, moveDxHist, ...r }) => [name, r])));
  for (const r of res) if (r.moveDxHist) console.log(`${r.name}: window step sizes`, r.moveDxHist);
  const out = arg("--out");
  if (out) { writeFileSync(out, JSON.stringify(res, null, 2)); console.log(`saved → ${out}`); }
  const cmp = arg("--compare");
  if (cmp) {
    const old = Object.fromEntries(JSON.parse(readFileSync(cmp, "utf8")).map((r) => [r.name, r]));
    const keys = ["fps", "intervalSd", "unevenPct", "costMean", "costP95"];
    console.log("\nchange vs", cmp);
    console.table(Object.fromEntries(res.map((r) => [r.name, Object.fromEntries(keys.map((k) => [k, old[r.name] ? `${old[r.name][k]} → ${r[k]}` : r[k]]))])));
  }
} catch (e) {
  console.error(e);
  process.exitCode = 1;
} finally {
  await cleanup();
}
